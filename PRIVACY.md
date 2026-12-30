# Política de privacidade

Vale para o programa Rusc Downloader e para a extensão dele no Chrome, Edge, Brave e Firefox.
Última atualização: 30 de dezembro de 2026. *English summary below.*

**O Rusc não envia seus dados aos autores do projeto nem a terceiros**, a não ser que você ligue um plugin que
faça isso (veja abaixo). Não há conta, telemetria, anúncios nem
servidor do projeto.

## O que a extensão usa

Ao capturar um download, ou quando você clica em **Baixar com Rusc**, a extensão entrega ao programa Rusc
instalado no mesmo computador:

- o link e o nome do arquivo;
- a página de onde o download saiu;
- os cookies que o navegador enviaria a esse link, inclusive os de login: sem eles, arquivos que exigem entrar
  no site não baixam;
- a identificação do navegador (`User-Agent`).

Essa entrega não sai do computador. Com o Rusc da Microsoft Store ela usa uma conexão interna (`127.0.0.1`), assinada
com uma chave criada quando você conecta o navegador e guardada só na extensão e no Rusc.

Ela também observa se a tecla de pular (Alt, Shift ou Ctrl) está apertada, para deixar o download com o
navegador. Nenhuma outra tecla é registrada, e o conteúdo das páginas não é lido. Downloads de janelas anônimas
não são capturados.

As regras de captura ficam no armazenamento do navegador. Se você ligou a sincronização dele, é o próprio
navegador que as leva para os seus outros computadores.

## O que o programa guarda

- A lista de downloads (link, página de origem, nome, pasta e datas) e as configurações ficam só no seu
  computador, em `%LOCALAPPDATA%\Rusc Downloader` (na versão da Microsoft Store, na pasta que o Windows reserva
  para o programa). Os cookies são apagados quando o download termina.
- Remover um download da lista apaga o registro dele. A desinstalação pergunta se deve apagar o resto; na
  versão da Microsoft Store, o Windows apaga tudo ao desinstalar. Os arquivos baixados ficam.

## Com quem o programa se comunica

- Com o site do arquivo que você pediu, que recebe os dados acima como receberia do navegador.
- Com o GitHub, para procurar versões novas do Rusc e dos componentes de vídeo. Nenhum dado seu vai junto,
  além do que toda conexão mostra, como o endereço IP. A procura por versões do Rusc pode ser desligada nas
  configurações; a versão da Microsoft Store é atualizada pela loja e não faz essa procura.
- Com os sites dos plugins que você instalar e ligar. Nenhum vem ligado. Antes de ligar, o Rusc mostra os sites e
  o que o plugin fica sabendo: os links que você adiciona desses sites ou o nome, o tamanho e o site de cada
  download concluído. O **Aviso no Telegram**, por exemplo, manda o nome e o tamanho para o Telegram. As opções
  que você preenche, como o token, ficam no seu computador e são entregues só a esse plugin.

## Dúvidas

Abra uma [issue](https://github.com/Bacurovisk/rusc-downloader/issues), sem incluir dados pessoais. Mudanças
nesta política aparecem no histórico deste arquivo.

## English summary

When a download is captured, or when you choose "Baixar com Rusc", the extension passes the file link and name,
the page it came from, the cookies for that link (including sign-in cookies) and the browser's user agent to the
Rusc Downloader program installed on the same computer, only so it can download the file. The program sends them
only to the site that hosts the file. Optional plugins, off by default and never installed by the extension, may
send a file's name, size and site to the services they list; they never receive cookies. Cookies are deleted when the download finishes. Nothing is sent to the
developers, sold, shared with third parties or used for ads, analytics or credit purposes. The use of
information received from Chrome APIs complies with the
[Chrome Web Store User Data Policy](https://developer.chrome.com/docs/webstore/program-policies/user-data-faq),
including the Limited Use requirements.
