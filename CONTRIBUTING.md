# Como contribuir

Toda ajuda é bem-vinda: relatar um problema, sugerir um recurso, melhorar a documentação ou enviar
código. Ao participar, você concorda com o [Código de Conduta](CODE_OF_CONDUCT.md).

## Relatar um problema ou sugerir algo

1. Veja se já existe uma [issue](https://github.com/Bacurovisk/rusc-downloader/issues) sobre o assunto.
2. Se não existir, [abra uma](https://github.com/Bacurovisk/rusc-downloader/issues/new/choose) e
   preencha o formulário.

Falhas de segurança **não** vão em issues, que são públicas: siga a
[política de segurança](SECURITY.md).

## Enviar código

Correções pequenas podem ir direto num pull request. Antes de um recurso novo ou de uma mudança
grande, abra uma issue para combinar a ideia.

O que orienta o projeto:

- Pouco uso de RAM: o núcleo fica em segundo plano e a janela só existe quando é aberta.
- Interface simples e direta.
- Nada de hooks nem injeção de DLL: só APIs oficiais do Windows e dos navegadores.
- Nenhum componente ou atualização é instalado sem o clique da pessoa.

A divisão em crates, o caminho de um download e o protocolo entre as partes estão em
[Arquitetura](docs/desenvolvimento.md#arquitetura).

### Preparar o ambiente

Os requisitos e os comandos para compilar e rodar estão em [Compilar](docs/desenvolvimento.md#compilar). Para a
extensão do navegador, veja
[Testar a extensão a partir do código](docs/desenvolvimento.md#testar-a-extensão-a-partir-do-código).

### Antes de abrir o pull request

O CI recusa código fora do formato, com avisos ou com testes falhando. Rode o mesmo no seu PC:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
node --test extension/test/rules.test.mjs extension/test/local.test.mjs   # se mexeu na extensão
```

**Não rode o `installer\test.ps1` no PC em que você usa o Rusc**: ele termina desinstalando o programa.

Além disso:

- Mantenha cada pull request num assunto só.
- Inclua testes quando mudar o comportamento do núcleo, do protocolo ou das regras da extensão.
- Atualize o `README.md`, a versão em inglês (`README.en.md`) e os arquivos de `docs/` junto se a mudança afetar recursos,
  uso, build ou estrutura do projeto.
- Se mexer na janela, inclua uma captura de tela e siga o [guia de acessibilidade](ACCESSIBILITY.md#ao-mudar-a-interface).
- Escreva textos da interface, comentários e documentação em português (Brasil). Texto novo da interface
  precisa também da tradução em `crates/rusc-i18n/lang/en.txt` ou, na extensão, em `extension/_locales`;
  os testes mostram o que falta. Idiomas novos são bem-vindos: veja [Idiomas](docs/guia.md#idiomas).
- Nos commits, use o mesmo estilo do histórico: `feat: ...`, `fix: ...`, `docs: ...`.

## Licença

O projeto usa a [GPL-3.0-or-later](LICENSE). Ao enviar uma contribuição, você concorda em
distribuí-la sob essa mesma licença.
