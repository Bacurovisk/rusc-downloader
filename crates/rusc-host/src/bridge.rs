//! Ponte entre o navegador (stdin/stdout) e o núcleo (named pipe).
//!
//! Os dois lados usam o mesmo enquadramento (`u32` LE + JSON), então a ponte
//! só confere o pedido, repassa e devolve a resposta correspondente.
//! Eventos do núcleo (progresso etc.) são descartados: a extensão não precisa.

use rusc_i18n::t;
use rusc_ipc::{Request, RequestEnvelope, ServerMessage, read_message, write_message};
use serde_json::Value;
use std::future::Future;
use std::io;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, ReadHalf, WriteHalf};

/// Tempo máximo esperando a resposta do núcleo a um pedido.
const REPLY_TIMEOUT: Duration = Duration::from_secs(10);

/// Só estes métodos podem vir do navegador. Uma página da web nunca fala
/// com o host (só a extensão autorizada no manifesto), mas mesmo assim a
/// extensão não precisa pausar, apagar ou encerrar nada.
fn allowed(req: &Request) -> bool {
    matches!(
        req,
        Request::Hello { .. } | Request::Add(_) | Request::ShowWindow
    )
}

/// Converte a mensagem do navegador em pedido, ou explica por que não dá.
fn parse(msg: Value) -> Result<RequestEnvelope, String> {
    let env: RequestEnvelope =
        serde_json::from_value(msg).map_err(|e| t!("pedido inválido: {e}", e))?;
    if !allowed(&env.request) {
        return Err(t!("método não permitido para a extensão"));
    }
    Ok(env)
}

struct Conn<S> {
    reader: ReadHalf<S>,
    writer: WriteHalf<S>,
}

/// Repassa um pedido e espera a resposta com o mesmo `id`.
async fn forward<S>(conn: &mut Conn<S>, env: &RequestEnvelope) -> io::Result<ServerMessage>
where
    S: AsyncRead + AsyncWrite,
{
    write_message(&mut conn.writer, env)
        .await
        .map_err(io::Error::other)?;
    loop {
        let msg = read_message::<_, ServerMessage>(&mut conn.reader)
            .await
            .map_err(io::Error::other)?;
        match msg {
            Some(m @ ServerMessage::Response { id, .. }) if id == env.id => return Ok(m),
            Some(_) => continue, // evento ou resposta antiga
            None => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    t!("o núcleo fechou a conexão"),
                ));
            }
        }
    }
}

/// Atende o navegador até ele fechar o stdin.
///
/// `connect` abre (ou inicia e abre) a conexão com o núcleo; só é chamado
/// quando chega o primeiro pedido válido e de novo se a conexão cair.
pub async fn run<I, O, S, C, F>(mut input: I, mut output: O, mut connect: C) -> io::Result<()>
where
    I: AsyncRead + Unpin,
    O: AsyncWrite + Unpin,
    S: AsyncRead + AsyncWrite,
    C: FnMut() -> F,
    F: Future<Output = io::Result<S>>,
{
    let mut conn: Option<Conn<S>> = None;
    loop {
        let msg = match read_message::<_, Value>(&mut input).await {
            Ok(Some(m)) => m,
            Ok(None) => return Ok(()),
            Err(e) => return Err(io::Error::other(e)),
        };
        let id = msg.get("id").and_then(Value::as_u64).unwrap_or(0);
        let reply = match parse(msg) {
            Err(e) => ServerMessage::err(id, e),
            Ok(env) => match exchange(&mut conn, &mut connect, &env).await {
                Ok(reply) => reply,
                Err(e) => {
                    conn = None;
                    ServerMessage::err(id, t!("o Rusc Downloader não respondeu: {e}", e))
                }
            },
        };
        write_message(&mut output, &reply)
            .await
            .map_err(io::Error::other)?;
    }
}

async fn exchange<S, C, F>(
    conn: &mut Option<Conn<S>>,
    connect: &mut C,
    env: &RequestEnvelope,
) -> io::Result<ServerMessage>
where
    S: AsyncRead + AsyncWrite,
    C: FnMut() -> F,
    F: Future<Output = io::Result<S>>,
{
    let c = match conn {
        Some(c) => c,
        None => {
            let (reader, writer) = tokio::io::split(connect().await?);
            conn.insert(Conn { reader, writer })
        }
    };
    tokio::time::timeout(REPLY_TIMEOUT, forward(c, env))
        .await
        .map_err(|_| io::Error::new(io::ErrorKind::TimedOut, t!("tempo esgotado")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusc_ipc::{Event, ResponseData};
    use tokio::io::{AsyncWriteExt, DuplexStream, duplex};

    /// Núcleo de mentira: manda um evento antes de cada resposta.
    async fn fake_core(stream: DuplexStream) {
        let (mut r, mut w) = tokio::io::split(stream);
        while let Ok(Some(env)) = read_message::<_, RequestEnvelope>(&mut r).await {
            let ev = ServerMessage::Event {
                event: Event::DownloadRemoved { id: 1 },
            };
            write_message(&mut w, &ev).await.unwrap();
            let data = match env.request {
                Request::Add(a) => {
                    assert_eq!(a.cookies.as_deref(), Some("s=1"));
                    ResponseData::Ok
                }
                _ => ResponseData::Hello {
                    server_version: "t".into(),
                    protocol: 1,
                },
            };
            write_message(&mut w, &ServerMessage::ok(env.id, data))
                .await
                .unwrap();
        }
    }

    async fn send(w: &mut DuplexStream, json: &str) {
        let v: Value = serde_json::from_str(json).unwrap();
        write_message(w, &v).await.unwrap();
    }

    async fn recv(r: &mut DuplexStream) -> ServerMessage {
        read_message(r).await.unwrap().unwrap()
    }

    #[tokio::test]
    async fn forwards_and_filters() {
        let (mut browser, host_io) = duplex(64 * 1024);
        let (host_in, host_out) = tokio::io::split(host_io);
        let mut connects = 0;
        let host = tokio::spawn(run(host_in, host_out, move || {
            connects += 1;
            assert_eq!(connects, 1, "deve reaproveitar a conexão");
            let (a, b) = duplex(64 * 1024);
            tokio::spawn(fake_core(b));
            async move { Ok(a) }
        }));

        send(
            &mut browser,
            r#"{"id":1,"method":"hello","params":{"client":"ext","protocol":1}}"#,
        )
        .await;
        assert!(matches!(
            recv(&mut browser).await,
            ServerMessage::Response {
                id: 1,
                data: Some(ResponseData::Hello { .. }),
                ..
            }
        ));

        send(
            &mut browser,
            r#"{"id":2,"method":"add","params":{"url":"https://a/b","cookies":"s=1"}}"#,
        )
        .await;
        assert_eq!(
            recv(&mut browser).await,
            ServerMessage::ok(2, ResponseData::Ok)
        );

        // Métodos perigosos não passam.
        send(&mut browser, r#"{"id":3,"method":"shutdown"}"#).await;
        let ServerMessage::Response {
            id: 3,
            error: Some(e),
            ..
        } = recv(&mut browser).await
        else {
            panic!("esperava erro");
        };
        assert!(e.contains("não permitido"));

        send(&mut browser, r#"{"id":4,"method":"inventado"}"#).await;
        assert!(matches!(
            recv(&mut browser).await,
            ServerMessage::Response {
                id: 4,
                error: Some(_),
                ..
            }
        ));

        browser.shutdown().await.unwrap();
        drop(browser);
        host.await.unwrap().unwrap();
    }

    #[tokio::test]
    async fn reports_core_unavailable() {
        let (mut browser, host_io) = duplex(64 * 1024);
        let (host_in, host_out) = tokio::io::split(host_io);
        tokio::spawn(run(host_in, host_out, || async {
            Err::<DuplexStream, _>(io::Error::new(io::ErrorKind::NotFound, "sem núcleo"))
        }));
        send(&mut browser, r#"{"id":7,"method":"show_window"}"#).await;
        let ServerMessage::Response {
            id: 7,
            error: Some(e),
            ..
        } = recv(&mut browser).await
        else {
            panic!("esperava erro");
        };
        assert!(e.contains("não respondeu"), "{e}");
    }
}
