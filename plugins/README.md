# Como escrever um plugin

> Experimental: a forma dos plugins ainda pode mudar entre versões do Rusc.

Um plugin é uma pasta com dois arquivos: `plugin.json`, que diz quem ele é e o que pode fazer, e
`main.lua`, o código. Os dois exemplos desta pasta, [`github-latest`](github-latest) e
[`telegram`](telegram), são os plugins oficiais; copiar um deles é o jeito mais rápido de começar.

## `plugin.json`

```json
{
  "id": "meu-plugin",
  "name": "Meu plugin",
  "version": "1.0.0",
  "description": "O que ele faz, em uma frase.",
  "author": "Seu nome",
  "sites": ["exemplo.com"],
  "hooks": ["on_add"],
  "settings": [{ "key": "token", "label": "Chave de acesso", "secret": true }]
}
```

| Campo | |
|---|---|
| `id` | Letras minúsculas, números e hífen, até 40. É também o nome da pasta depois de instalado. |
| `name`, `version` | Obrigatórios. |
| `description`, `author` | Opcionais; aparecem na janela. |
| `sites` | Domínios que o plugin acessa e de que recebe links, até 10. Os subdomínios estão incluídos. Não valem IPs nem `localhost`. |
| `hooks` | Quando ele roda: `on_add`, `on_finish` ou os dois. |
| `settings` | Opções que o usuário preenche na janela, até 5, sempre texto. `secret` esconde o que é digitado. |

## `main.lua`

O código devolve uma tabela com as funções declaradas em `hooks`. A linguagem é
[Luau](https://luau.org), um Lua 5.1 com acréscimos como `` `texto {variável}` `` e `+=`.

```lua
local function on_add(download)
    local page = rusc.get(download.url)
    local file = page.body:match('href="([^"]+%.zip)"')
    if not file then
        return nil
    end
    return { url = file }
end

return { on_add = on_add }
```

### `on_add(download)`

Roda quando começa um download de um dos `sites`, antes de o Rusc falar com o servidor. Recebe
`download.url`. Devolva:

- `nil` para não mudar nada (faça isso cedo, sem buscar páginas, nos links que não interessam);
- `{ url = "...", file_name = "..." }` para trocar o link. `file_name` é opcional. O link pode ser de outro
  site, mas precisa ser `http` ou `https`, não pode ser da rede local, e um `https` não vira `http`.

Se dois plugins tratam o mesmo site, vale o primeiro que devolver um link.

### `on_finish(download)`

Roda depois de cada download concluído, de qualquer site. Recebe `download.name`, `download.size` (em bytes) e
`download.site` (só o domínio, ou `nil`). O que ela devolve é ignorado.

### `rusc`

| | |
|---|---|
| `rusc.get(url, cabeçalhos)` | Busca uma página de um dos `sites`. Devolve `{ status, body }`. |
| `rusc.post(url, corpo, cabeçalhos)` | O mesmo, enviando `corpo` (texto). Não segue redirecionamentos. |
| `rusc.json_decode(texto)`, `rusc.json_encode(valor)` | JSON. `null` vira `nil`. |
| `rusc.settings` | As opções preenchidas, pela `key`. As vazias são `nil`. |
| `rusc.log(texto)` | Escreve no `rusc-core.log`. |

`cabeçalhos` é opcional: `{ Accept = "application/json" }`. Os cookies do navegador nunca são enviados.

### Erros e limites

- `error("mensagem", 0)` encerra o plugin e mostra a mensagem na tela de plugins. O download continua com o
  link original.
- Por chamada: 30 segundos no total, 5 de processamento, 32 MB de memória, 20 páginas de até 2 MB cada.
- Cada chamada começa do zero: variáveis não passam de uma para a outra.
- Não existem `io`, `require`, `os.execute` nem `debug`; `os.time`, `os.date` e as bibliotecas `string`,
  `table`, `math`, `utf8`, `bit32`, `buffer` e `coroutine` funcionam.

## Testar e distribuir

1. Em **Configurações** → **Gerenciar plugins** → **Instalar plugin**, escolha o `plugin.json` da sua pasta. O Rusc copia
   os dois arquivos; depois de mudar o código, instale de novo do mesmo jeito.
2. Adicione um link do site e veja o resultado. Erros aparecem na tela de plugins e no
   `%LOCALAPPDATA%\Rusc Downloader\rusc-core.log`.
3. Para passar a outras pessoas, compacte os dois arquivos num `.zip` (na raiz ou dentro de uma única pasta):

   ```powershell
   Compress-Archive .\meu-plugin\* meu-plugin.zip
   ```

Plugins que contornem login, pagamento ou proteção contra cópia não entram neste repositório.
