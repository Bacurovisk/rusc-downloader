//! Enquadramento: `u32` little-endian com o tamanho + JSON UTF-8.
//! É o mesmo formato do native messaging dos navegadores.

use serde::{Serialize, de::DeserializeOwned};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Tamanho máximo de uma mensagem. Precisa caber a lista inteira de quem nunca
/// a limpa: com 1 MiB, a janela não abria a partir de uns 2 mil downloads.
/// (O Chrome só aceita 1 MiB do host nativo, mas ele só recebe respostas curtas.)
pub const MAX_FRAME_LEN: usize = 64 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error("erro de E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON inválido: {0}")]
    Json(#[from] serde_json::Error),
    #[error("mensagem grande demais ({0} bytes)")]
    TooLarge(usize),
}

/// Serializa uma mensagem já com o prefixo de tamanho.
pub fn encode<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let body = serde_json::to_vec(msg)?;
    if body.len() > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge(body.len()));
    }
    let mut out = Vec::with_capacity(4 + body.len());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    Ok(out)
}

/// Lê uma mensagem. Devolve `Ok(None)` se a conexão foi fechada de forma
/// limpa antes de começar uma nova mensagem.
pub async fn read_message<R, T>(reader: &mut R) -> Result<Option<T>, FrameError>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut len_buf = [0u8; 4];
    match reader.read_exact(&mut len_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_FRAME_LEN {
        return Err(FrameError::TooLarge(len));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body).await?;
    Ok(Some(serde_json::from_slice(&body)?))
}

/// Escreve uma mensagem e dá flush.
pub async fn write_message<W, T>(writer: &mut W, msg: &T) -> Result<(), FrameError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let bytes = encode(msg)?;
    writer.write_all(&bytes).await?;
    writer.flush().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Request, RequestEnvelope};

    #[tokio::test]
    async fn roundtrip_over_duplex() {
        let (mut a, mut b) = tokio::io::duplex(64 * 1024);
        let msg = RequestEnvelope {
            id: 42,
            request: Request::List,
        };
        write_message(&mut a, &msg).await.unwrap();
        write_message(&mut a, &msg).await.unwrap();
        drop(a);
        let got: RequestEnvelope = read_message(&mut b).await.unwrap().unwrap();
        assert_eq!(got, msg);
        let got: RequestEnvelope = read_message(&mut b).await.unwrap().unwrap();
        assert_eq!(got, msg);
        let end: Option<RequestEnvelope> = read_message(&mut b).await.unwrap();
        assert!(end.is_none());
    }

    #[tokio::test]
    async fn rejects_oversized_frame() {
        let (mut a, mut b) = tokio::io::duplex(64);
        let len = (MAX_FRAME_LEN as u32 + 1).to_le_bytes();
        a.write_all(&len).await.unwrap();
        let r: Result<Option<RequestEnvelope>, _> = read_message(&mut b).await;
        assert!(matches!(r, Err(FrameError::TooLarge(_))));
    }
}
