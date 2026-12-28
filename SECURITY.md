# Política de segurança

## Versões com suporte

Só a [versão mais recente](https://github.com/Bacurovisk/rusc-downloader/releases/latest) recebe
correções de segurança. Antes de relatar, atualize e veja se o problema continua.

## Como relatar uma falha

**Não abra uma issue pública.** Use o formulário privado do GitHub:

**[Relatar uma falha de segurança](https://github.com/Bacurovisk/rusc-downloader/security/advisories/new)**
(aba *Security* do repositório, botão *Report a vulnerability*; é preciso ter uma conta no GitHub)

Conte, se possível:

- a versão do Rusc e a do Windows;
- os passos para reproduzir, ou um exemplo que demonstre a falha;
- o que alguém conseguiria fazer com ela.

Não envie o arquivo `rusc.db` nem cookies ou senhas: eles podem dar acesso às suas contas.

A conversa continua no próprio relato, em particular. Não há prazo garantido de resposta. Confirmada a
falha, a correção sai numa versão nova e o aviso é publicado depois, com crédito a quem relatou, se a
pessoa quiser. Por favor, espere a correção sair antes de divulgar os detalhes.

## O que interessa

Alguns exemplos:

- instalar uma atualização do Rusc sem a assinatura correta, ou componentes de vídeo com conteúdo trocado;
- um site ou outra extensão conseguir dar ordens ao Rusc pelo navegador;
- outro usuário do PC, ou alguém na rede, conseguir controlar o núcleo;
- gravar um arquivo fora da pasta de destino, ou executar algo por causa do nome ou do link de um download;
- um plugin rodar sem a aprovação do usuário, acessar algo além do que declarou, ou sair do processo isolado;
- vazar cookies ou senhas dos links;
- um arquivo baixado ficar sem o Mark-of-the-Web quando deveria ter.

## O que não é falha do Rusc

- O aviso do SmartScreen ao instalar: os executáveis ainda não têm assinatura digital do Windows. O
  README mostra [como conferir o arquivo](README.md#conferir-o-arquivo), e a
  [política de assinatura](docs/assinatura.md) diz em que pé isso está.
- Um arquivo malicioso baixado de um site: relate ao site. O que o Rusc faz para ajudar está em
  [Segurança dos arquivos baixados](docs/guia.md#segurança-dos-arquivos-baixados).
- Falhas no [yt-dlp](https://github.com/yt-dlp/yt-dlp/security), no ffmpeg ou no
  [Deno](https://github.com/denoland/deno/security): relate ao projeto correspondente. Se o problema for a
  forma como o Rusc os usa, relate aqui.
