-- Avisa numa conversa do Telegram quando um download termina.
--
-- 1. No Telegram, fale com @BotFather, mande /newbot e copie o token.
-- 2. Mande uma mensagem qualquer para o seu bot novo.
-- 3. Descubra o ID da sua conversa (o @userinfobot responde com ele).

local function size(bytes)
    if not bytes then
        return ""
    end
    local units = { "B", "KB", "MB", "GB", "TB" }
    local i = 1
    while bytes >= 1024 and i < #units do
        bytes /= 1024
        i += 1
    end
    local text = string.format(i == 1 and "%d" or "%.1f", bytes):gsub("%.", ",")
    return ` ({text} {units[i]})`
end

local function on_finish(download)
    local token, chat = rusc.settings.token, rusc.settings.chat
    if not token or not chat then
        error("preencha o token e o ID da conversa nas opções do plugin", 0)
    end
    local reply = rusc.post(
        `https://api.telegram.org/bot{token}/sendMessage`,
        rusc.json_encode({
            chat_id = chat,
            text = `Download concluído: {download.name}{size(download.size)}`,
        }),
        { ["Content-Type"] = "application/json" }
    )
    if reply.status == 401 or reply.status == 404 then
        error("o Telegram não aceitou o token do bot", 0)
    elseif reply.status ~= 200 then
        error(`o Telegram respondeu {reply.status}; confira o ID da conversa`, 0)
    end
end

return { on_finish = on_finish }
