-- Troca a página de um projeto do GitHub pelo arquivo para Windows da última
-- versão publicada. Aceita:
--   https://github.com/dono/projeto
--   https://github.com/dono/projeto/releases
--   https://github.com/dono/projeto/releases/latest
--   https://github.com/dono/projeto/releases/tag/v1.0

-- Quanto maior, melhor para um Windows de 64 bits. nil = não serve.
local function score(name)
    name = name:lower()
    local points
    if name:find("%.exe$") then
        points = 40
    elseif name:find("%.msi$") then
        points = 35
    elseif name:find("%.zip$") or name:find("%.7z$") then
        points = 10
    else
        return nil
    end
    for _, other in { "linux", "darwin", "macos", "osx", "android", "freebsd", "source", "symbols" } do
        if name:find(other, 1, true) then
            return nil
        end
    end
    if name:find("arm") or name:find("aarch") then
        return nil
    end
    if name:find("win") then
        points += 20
    elseif points < 30 then
        return nil -- um .zip que não diz ser para Windows
    end
    if name:find("setup") or name:find("install") then
        points += 8
    end
    if name:find("64") then
        points += 6
    elseif name:find("32") or name:find("x86") or name:find("i[36]86") then
        points -= 6
    end
    return points
end

local function release_path(url)
    local path = url:gsub("[?#].*$", ""):gsub("/+$", "")
    local owner, repo, rest = path:match("^https?://w*%.?github%.com/([%w._-]+)/([%w._-]+)(.*)$")
    if not owner then
        return nil
    end
    local base = `{owner}/{repo:gsub("%.git$", "")}/releases/`
    if rest == "" or rest == "/releases" or rest == "/releases/latest" then
        return base .. "latest"
    end
    local tag = rest:match("^/releases/tag/([^/]+)$")
    return tag and `{base}tags/{tag}`
end

local function on_add(download)
    local path = release_path(download.url)
    if not path then
        return nil -- outro tipo de link: baixa como está
    end
    local page = rusc.get(`https://api.github.com/repos/{path}`, {
        Accept = "application/vnd.github+json",
    })
    if page.status == 404 then
        error("este projeto não tem uma versão publicada", 0)
    elseif page.status == 403 or page.status == 429 then
        error("o GitHub recusou por excesso de consultas; tente mais tarde", 0)
    elseif page.status ~= 200 then
        error(`o GitHub respondeu {page.status}`, 0)
    end

    local best, best_score
    for _, asset in rusc.json_decode(page.body).assets do
        local points = score(asset.name)
        if points and (not best or points > best_score) then
            best, best_score = asset, points
        end
    end
    if not best then
        error("a última versão não tem arquivo para Windows", 0)
    end
    return { url = best.browser_download_url, file_name = best.name }
end

return { on_add = on_add }
