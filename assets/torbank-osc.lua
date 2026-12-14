-- torbank oynatıcı arayüzü (mpv'nin varsayılan OSC'si yerine)
-- Üstte geri butonu + başlık, altta zaman çubuğu ve kontroller,
-- altyazı / ses dili menüleri, tam ekran (uygulama penceresiyle birlikte).

local mp = require("mp")
local utils = require("mp.utils")

local ov = mp.create_osd_overlay("ass-events")

local W, H, S = 1280, 720, 1
local mouse = { x = -1, y = -1, inside = false }
local last_move = 0
local buttons = {}
local menu = nil          -- nil | "sub" | "audio" | "eps" | "boy"
-- canlı yayında süre ve sarma yok (yayının kendi saati işe yaramaz sayılar verir)
local canli = mp.get_opt("torbank-canli") == "1"
local drag = nil          -- nil | "seek" | "vol"
local fs = false
local last_data = ""
local embedded = false
local sub_lifted = nil
local wait_since = nil

local FONT = "Segoe UI"
local WHITE = "FFFFFF"
local DIM = "B4B4B4"
local PANEL = "1C1A18"     -- BGR: koyu gri

---------------------------------------------------------------- yardımcılar

local function now() return mp.get_time() end

local function fmt(t)
    if not t or t < 0 then t = 0 end
    t = math.floor(t)
    local h = math.floor(t / 3600)
    local m = math.floor((t % 3600) / 60)
    local s = t % 60
    if h > 0 then return string.format("%d:%02d:%02d", h, m, s) end
    return string.format("%d:%02d", m, s)
end

local function esc(s)
    s = tostring(s or "")
    s = s:gsub("\\", "/"):gsub("{", "("):gsub("}", ")"):gsub("\n", " ")
    return s
end

-- a: 0 (opak) .. 255 (görünmez)
local function style(color, a)
    return string.format("\\bord0\\shad0\\1c&H%s&\\1a&H%02X&", color, a)
end

local out = {}
local function emit(s) out[#out + 1] = s end

-- Mutlak koordinatlarla çizim
local function shape(path, color, a, extra)
    emit(string.format("{\\an7\\pos(0,0)%s%s\\p1}%s{\\p0}", style(color, a), extra or "", path))
end

local function n(v) return string.format("%.1f", v) end

local function rrect_path(x, y, w, h, r)
    r = math.min(r, w / 2, h / 2)
    local k = r * 0.4477
    local x2, y2 = x + w, y + h
    return table.concat({
        "m", n(x + r), n(y),
        "l", n(x2 - r), n(y),
        "b", n(x2 - k), n(y), n(x2), n(y + k), n(x2), n(y + r),
        "l", n(x2), n(y2 - r),
        "b", n(x2), n(y2 - k), n(x2 - k), n(y2), n(x2 - r), n(y2),
        "l", n(x + r), n(y2),
        "b", n(x + k), n(y2), n(x), n(y2 - k), n(x), n(y2 - r),
        "l", n(x), n(y + r),
        "b", n(x), n(y + k), n(x + k), n(y), n(x + r), n(y),
    }, " ")
end

local function rrect(x, y, w, h, r, color, a)
    if w <= 0 or h <= 0 then return end
    shape(rrect_path(x, y, w, h, r), color, a)
end

local function circle(cx, cy, r, color, a)
    rrect(cx - r, cy - r, r * 2, r * 2, r, color, a)
end

-- 24x24 ızgarada tanımlı ikonu (cx,cy) merkezli, size boyutunda çizer
local function icon(path, cx, cy, size, color, a)
    local sc = size / 24
    local ox, oy = cx - size / 2, cy - size / 2
    local toks, i = {}, 0
    for tok in path:gmatch("%S+") do
        local v = tonumber(tok)
        if v then
            i = i + 1
            if i % 2 == 1 then
                toks[#toks + 1] = n(ox + v * sc)
            else
                toks[#toks + 1] = n(oy + v * sc)
            end
        else
            i = 0
            toks[#toks + 1] = tok
        end
    end
    shape(table.concat(toks, " "), color, a)
end

local function text(x, y, s, size, color, a, align, bold)
    emit(string.format("{\\an%d\\pos(%s,%s)\\fn%s\\fs%s%s\\b%d\\q2}%s",
        align or 4, n(x), n(y), FONT, n(size), style(color, a), bold and 1 or 0, esc(s)))
end

local function hit(x, y, w, h)
    return mouse.inside and mouse.x >= x and mouse.x <= x + w and mouse.y >= y and mouse.y <= y + h
end

local function button(x, y, w, h, action)
    buttons[#buttons + 1] = { x = x, y = y, w = w, h = h, action = action }
    return hit(x, y, w, h)
end

---------------------------------------------------------------- ikonlar

local I = {
    play = "m 7 4.5 b 7 3.7 7.9 3.2 8.6 3.7 l 19.4 11.1 b 20 11.5 20 12.5 19.4 12.9 l 8.6 20.3 b 7.9 20.8 7 20.3 7 19.5",
    pause = "m 6 4 l 10 4 l 10 20 l 6 20 m 14 4 l 18 4 l 18 20 l 14 20",
    back10 = "m 11.5 6 l 11.5 18 l 3 12 m 21 6 l 21 18 l 12.5 12",
    fwd10 = "m 12.5 6 l 12.5 18 l 21 12 m 3 6 l 3 18 l 11.5 12",
    vol = "m 3 9 l 7 9 l 12 4.5 l 12 19.5 l 7 15 l 3 15 m 14.5 8.3 b 16.3 10.3 16.3 13.7 14.5 15.7 l 15.7 16.8 b 18.1 14.3 18.1 9.7 15.7 7.2 m 17.1 5.6 b 20.4 9.1 20.4 14.9 17.1 18.4 l 18.3 19.5 b 22.2 15.4 22.2 8.6 18.3 4.5",
    mute = "m 3 9 l 7 9 l 12 4.5 l 12 19.5 l 7 15 l 3 15 m 14.6 9.6 l 15.8 8.4 l 22 14.6 l 20.8 15.8 m 20.8 8.4 l 22 9.6 l 15.8 15.8 l 14.6 14.6",
    sub = "m 2.5 6.5 b 2.5 5.4 3.4 4.5 4.5 4.5 l 19.5 4.5 b 20.6 4.5 21.5 5.4 21.5 6.5 l 21.5 17.5 b 21.5 18.6 20.6 19.5 19.5 19.5 l 4.5 19.5 b 3.4 19.5 2.5 18.6 2.5 17.5 m 4.5 6.5 l 4.5 17.5 l 19.5 17.5 l 19.5 6.5 m 6.5 12 l 11 12 l 11 13.8 l 6.5 13.8 m 12.5 12 l 17.5 12 l 17.5 13.8 l 12.5 13.8 m 6.5 15 l 14 15 l 14 16.6 l 6.5 16.6",
    audio = "m 4 10 l 6.5 10 l 6.5 18 l 4 18 m 8.5 6 l 11 6 l 11 18 l 8.5 18 m 13 8.5 l 15.5 8.5 l 15.5 18 l 13 18 m 17.5 12 l 20 12 l 20 18 l 17.5 18",
    fs_on = "m 3 3 l 10 3 l 10 5.3 l 5.3 5.3 l 5.3 10 l 3 10 m 14 3 l 21 3 l 21 10 l 18.7 10 l 18.7 5.3 l 14 5.3 m 21 14 l 21 21 l 14 21 l 14 18.7 l 18.7 18.7 l 18.7 14 m 10 21 l 3 21 l 3 14 l 5.3 14 l 5.3 18.7 l 10 18.7",
    fs_off = "m 7.7 3 l 10 3 l 10 10 l 3 10 l 3 7.7 l 7.7 7.7 m 14 3 l 16.3 3 l 16.3 7.7 l 21 7.7 l 21 10 l 14 10 m 14 14 l 21 14 l 21 16.3 l 16.3 16.3 l 16.3 21 l 14 21 m 3 14 l 10 14 l 10 21 l 7.7 21 l 7.7 16.3 l 3 16.3",
    arrow = "m 3.5 12 l 10.5 5 l 12.1 6.6 l 7.8 10.9 l 20.5 10.9 l 20.5 13.1 l 7.8 13.1 l 12.1 17.4 l 10.5 19",
    check = "m 4 12.5 l 5.6 10.9 l 9.5 14.8 l 18.4 5.9 l 20 7.5 l 9.5 18",
    prev = "m 5 5 l 7.6 5 l 7.6 19 l 5 19 m 19 5 l 19 19 l 9 12",
    next = "m 16.4 5 l 19 5 l 19 19 l 16.4 19 m 5 5 l 15 12 l 5 19",
    eps = "m 3 4.5 l 21 4.5 l 21 6.8 l 3 6.8 m 3 10.8 l 21 10.8 l 21 13.2 l 3 13.2 m 3 17.2 l 14 17.2 l 14 19.5 l 3 19.5 m 16 15.5 l 21.5 18.35 l 16 21.2",
}

---------------------------------------------------------------- iz listesi

local LANGS = {
    tr = "Türkçe", tur = "Türkçe", en = "İngilizce", eng = "İngilizce",
    de = "Almanca", ger = "Almanca", deu = "Almanca", fr = "Fransızca", fre = "Fransızca", fra = "Fransızca",
    es = "İspanyolca", spa = "İspanyolca", it = "İtalyanca", ita = "İtalyanca",
    ja = "Japonca", jpn = "Japonca", ru = "Rusça", rus = "Rusça", ar = "Arapça", ara = "Arapça",
    pt = "Portekizce", por = "Portekizce", ko = "Korece", kor = "Korece", zh = "Çince", chi = "Çince", zho = "Çince",
    nl = "Felemenkçe", dut = "Felemenkçe", pl = "Lehçe", pol = "Lehçe", sv = "İsveççe", swe = "İsveççe",
    hi = "Hintçe", hin = "Hintçe", el = "Yunanca", gre = "Yunanca", he = "İbranice", heb = "İbranice",
}

local function track_label(t)
    if t.title and t.title:find("Türkçe (AI)", 1, true) then return "Türkçe (AI)" end
    if t.external and t.title and t.title:find("^Türkçe") then return t.title end
    local parts = {}
    local lang_code = t.lang
    local title = t.title
    if t.external then
        -- indirilen dosyalar: <id>.<dil>.<n>.srt
        local name = title or t["external-filename"] or ""
        name = name:match("([^/\\]+)$") or name
        local l, i = name:match("%.(%a%a%a?)%.(%d+)%.%a+$")
        if not l then l = name:match("%.(%a%a%a?)%.%a+$") end
        lang_code = lang_code or l
        title = i and ("Seçenek " .. (tonumber(i) + 1)) or nil
    end
    local lang = lang_code and (LANGS[lang_code:lower()] or lang_code:upper())
    if lang then parts[#parts + 1] = lang end
    if title and title ~= "" and title ~= t.lang then
        if #title > 34 then title = title:sub(1, 32) .. "…" end
        parts[#parts + 1] = title
    end
    if t.type == "audio" then
        local ch = t["demux-channel-count"]
        if ch and ch >= 6 then parts[#parts + 1] = (ch == 8 and "7.1" or "5.1") end
        if t.codec then parts[#parts + 1] = t.codec:upper() end
    elseif t.type == "sub" and not t.external then
        parts[#parts + 1] = "gömülü"
    end
    if #parts == 0 then parts[1] = "İz " .. t.id end
    return table.concat(parts, " · ")
end

local function is_tr(l)
    l = (l or ""):lower()
    return l == "tr" or l == "tur" or l:sub(1, 3) == "tr-"
end

-- Yalnız Türkçe altyazı gösterilir: öteki diller menüde de yer almaz, açılmaz da
local function turkce_alt(t)
    if is_tr(t.lang) then return true end
    if t.lang and t.lang ~= "" and t.lang ~= "und" then return false end
    local ad = (t.title or ""):lower()
    if ad:find("türk", 1, true) or ad:find("turk", 1, true) then return true end
    local dosya = t.external and (t["external-filename"] or ""):lower() or ""
    return dosya:find("%.tur?%.") ~= nil
end

local function tracks(kind)
    local list = {}
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == kind and (kind ~= "sub" or turkce_alt(t)) then list[#list + 1] = t end
    end
    return list
end

---------------------------------------------------------------- eylemler

local function set_fs(on)
    fs = on
    if embedded then
        mp.set_property_native("user-data/torbank/fs", on and 1 or 0)
    else
        mp.set_property_bool("fullscreen", on)
    end
end

local function go_back()
    if fs then set_fs(false) end
    mp.command("quit")
end

local function toggle_pause()
    mp.set_property_bool("pause", not mp.get_property_bool("pause", false))
end

local function seek_rel(s)
    if canli then return end
    mp.commandv("seek", tostring(s), "relative+exact")
end

local function seek_to_x(x, x0, w, exact)
    local dur = mp.get_property_number("duration")
    if not dur or dur <= 0 then return end
    local f = math.max(0, math.min(1, (x - x0) / w))
    mp.commandv("seek", tostring(f * dur), exact and "absolute+exact" or "absolute+keyframes")
end

local function vol_to_x(x, x0, w)
    local f = math.max(0, math.min(1, (x - x0) / w))
    mp.set_property_number("volume", math.floor(f * 100 + 0.5))
    mp.set_property_bool("mute", false)
end

---------------------------------------------------------------- çizim

local geo = {}

local function visible()
    if menu or drag then return true end
    if mp.get_property_bool("pause", false) then return true end
    if not mouse.inside then return false end
    if now() - last_move < 2.5 then return true end
    -- fare kontrollerin üstündeyse açık kalsın
    return mouse.y > H - 150 * S or mouse.y < 90 * S
end

-- Koyu kenardan açılan degrade. Yan yana bantlar yerine koyu kenardan başlayan,
-- giderek kısalan katmanlar üst üste çizilir ve kenarlar tam piksele oturur:
-- iki bandın ortak kenarındaki yarı saydam piksel açık renkli ince çizgi
-- bırakıyordu (videoda yatay çizgiler).
local function gradient(y, h, top_dark)
    local steps = math.max(16, math.min(48, math.floor(h / 5)))
    local function target(j)   -- j. bandın (1 = koyu kenar) hedef örtücülüğü
        if j > steps then return 0 end
        local dark = 1 - (j - 0.5) / steps
        return (dark ^ 1.4) * 225 / 255
    end
    local x2 = math.ceil(W)
    for j = steps, 1, -1 do
        -- katman j, koyu kenardan j. bandın sonuna kadar uzanır; bant j'deki
        -- pikselleri j..steps katmanları örter: (1-a_j) = (1-T_j) / (1-T_{j+1})
        local a = 1 - (1 - target(j)) / (1 - target(j + 1))
        local len = math.floor(h * j / steps + 0.5)
        local y0, y1
        if top_dark then
            y0, y1 = math.floor(y + 0.5), math.floor(y + 0.5) + len
        else
            y1 = math.floor(y + h + 0.5)
            y0 = y1 - len
        end
        local alpha = math.max(0, math.min(255, math.floor(255 - a * 255 + 0.5)))
        if alpha < 255 then
            shape(string.format("m 0 %d l %d %d l %d %d l 0 %d", y0, x2, y0, x2, y1, y1), "000000", alpha)
        end
    end
end


local function ai_state()
    return mp.get_property("user-data/torbank/ai_state", "") or ""
end

local function has_ai_track(list)
    for _, t in ipairs(list) do
        if t.title and t.title:find("Türkçe (AI)", 1, true) then return true end
    end
    return false
end

local function draw_menu(kind, anchor_x, bottom_y)
    local list = tracks(kind)
    local items = {}
    local cur = mp.get_property_native(kind == "sub" and "sid" or "aid")
    if kind == "sub" then
        items[#items + 1] = { label = "Kapalı", id = "no", on = (cur == false or cur == "no") }
    end
    for _, t in ipairs(list) do
        items[#items + 1] = { label = track_label(t), id = t.id, on = t.selected }
    end
    if kind == "sub" and not has_ai_track(list) then
        local st = ai_state()
        local label = "Türkçe (AI)"
        if st == "working" then
            label = "Türkçe (AI) · çevriliyor…"
        elseif st:sub(1, 6) == "error:" then
            label = "Türkçe (AI) · " .. st:sub(7)
        end
        items[#items + 1] = { label = label, ai = true, on = false }
    end
    if #items == 0 then
        items[#items + 1] = { label = "Ses izi yok", id = nil, on = false }
    end

    local pw = (kind == "sub" and 410 or 360) * S
    local ih = 42 * S
    local head = 46 * S
    local sync_h = (kind == "sub") and (4 * 46 * S + 14 * S) or 0
    local maxn = math.max(1, math.floor((bottom_y - 120 * S - sync_h) / ih))
    local shown = math.min(#items, maxn)
    local ph = head + shown * ih + 10 * S + sync_h
    local px = math.min(anchor_x - pw / 2, W - pw - 20 * S)
    px = math.max(20 * S, px)
    local py = bottom_y - ph

    geo.menu = { x = px, y = py, w = pw, h = ph }
    rrect(px, py + 3 * S, pw, ph, 14 * S, "000000", 150)
    rrect(px, py, pw, ph, 14 * S, PANEL, 18)
    text(px + 20 * S, py + head / 2 + 2 * S, kind == "sub" and "Altyazı" or "Ses", 17 * S, DIM, 0, 4, true)

    for i = 1, shown do
        local it = items[i]
        local y = py + head + (i - 1) * ih
        local over = false
        if it.ai then
            over = button(px + 6 * S, y, pw - 12 * S, ih, function()
                if ai_state() ~= "working" then
                    mp.set_property("user-data/torbank/ai_state", "working")
                    mp.set_property_native("user-data/torbank/ai", 1)
                end
            end)
        elseif it.id ~= nil then
            over = button(px + 6 * S, y, pw - 12 * S, ih, function()
                if kind == "sub" then
                    mp.set_property("sid", tostring(it.id))
                else
                    mp.set_property("aid", tostring(it.id))
                end
                menu = nil
            end)
        end
        if over then rrect(px + 6 * S, y + 2 * S, pw - 12 * S, ih - 4 * S, 9 * S, WHITE, 225) end
        if it.on then icon(I.check, px + 28 * S, y + ih / 2, 18 * S, WHITE, 0) end
        local col = it.on and WHITE or (it.ai and "FFD49F" or "DCDCDC")
        text(px + 48 * S, y + ih / 2, it.label, 18 * S, col, 0, 4, it.on)
    end

    if kind == "sub" then
        local y = py + head + shown * ih + 8 * S
        shape(string.format("m %s %s l %s %s l %s %s l %s %s", n(px + 16 * S), n(y), n(px + pw - 16 * S), n(y),
            n(px + pw - 16 * S), n(y + 1), n(px + 16 * S), n(y + 1)), WHITE, 220)
        y = y + 6 * S
        -- Senkron: altyazı erken geliyorsa + (geciktir), geç geliyorsa −
        local delay = mp.get_property_number("sub-delay", 0) or 0
        text(px + 20 * S, y + 23 * S, "Senkron", 16 * S, DIM, 0, 4, true)
        local bw, bh = 46 * S, 30 * S
        local bx = px + pw - 16 * S - 4 * bw - 3 * 6 * S - 70 * S
        local function sbtn(x, label, d)
            local over = button(x, y + 8 * S, bw, bh, function()
                mp.set_property_number("sub-delay", (mp.get_property_number("sub-delay", 0) or 0) + d)
                -- elle düzeltildi: uygulama bitişte sunucuya bildirir (sonraki izleyenlere)
                mp.set_property_native("user-data/torbank/el_kayma", 1)
            end)
            rrect(x, y + 8 * S, bw, bh, bh / 2, WHITE, over and 200 or 228)
            text(x + bw / 2, y + 8 * S + bh / 2, label, 15 * S, WHITE, 0, 5, false)
        end
        sbtn(bx, "−5", -5)
        sbtn(bx + bw + 6 * S, "−0.5", -0.5)
        local vx = bx + 2 * (bw + 6 * S)
        local over_v = button(vx, y + 8 * S, 70 * S, bh, function()
            mp.set_property_number("sub-delay", 0)
            mp.set_property_native("user-data/torbank/el_kayma", 1)
        end)
        text(vx + 35 * S, y + 8 * S + bh / 2, string.format("%+.1f sn", delay), 15 * S, over_v and "FFD49F" or WHITE, 0, 5, true)
        sbtn(vx + 70 * S + 6 * S, "+0.5", 0.5)
        sbtn(vx + 70 * S + 6 * S + bw + 6 * S, "+5", 5)

        y = y + 46 * S
        -- Otomatik eşitleme (torbank-sync.lua sesi dinleyip ayarlar)
        local as = mp.get_property_native("user-data/torbank/autosync") or ""
        local label, btn = "Otomatik eşitleme", "Yeniden dene"
        if as == "listening" then
            label = "Otomatik · sesi dinliyor…"
        elseif as:sub(1, 3) == "ok:" then
            label = "Otomatik · sese göre ayarlandı"
        elseif as == "manual" then
            label = "Otomatik · elle ayarladın"
            btn = "Otomatiğe dön"
        elseif as == "nosub" then
            label = "Otomatik · bu altyazıda yok"
        elseif as == "sunucu" then
            label = "Sese göre eşitlendi (tüm bölüm)"
        end
        text(px + 20 * S, y + 23 * S, label, 16 * S, DIM, 0, 4, true)
        local lw = 132 * S
        local lx = px + pw - 16 * S - lw
        local over = button(lx, y + 8 * S, lw, bh, function()
            mp.commandv("script-message", "torbank-autosync", "on")
        end)
        rrect(lx, y + 8 * S, lw, bh, bh / 2, WHITE, over and 200 or 228)
        text(lx + lw / 2, y + 8 * S + bh / 2, btn, 14 * S, WHITE, 0, 5, false)

        -- Görünüm: boyut ve konum (uygulama oynatma bitince ayarlara kaydeder)
        local function stepper(yy, title, value, minus, plus)
            text(px + 20 * S, yy + 23 * S, title, 16 * S, DIM, 0, 4, true)
            local vw = 86 * S
            local x2 = px + pw - 16 * S - bw
            local x1 = x2 - 6 * S - vw - 6 * S - bw
            for _, b in ipairs({ { x1, "−", minus }, { x2, "+", plus } }) do
                local ov = button(b[1], yy + 8 * S, bw, bh, function()
                    b[3]()
                    mp.set_property_native("user-data/torbank/gorunum", 1)
                end)
                rrect(b[1], yy + 8 * S, bw, bh, bh / 2, WHITE, ov and 200 or 228)
                text(b[1] + bw / 2, yy + 8 * S + bh / 2, b[2], 17 * S, WHITE, 0, 5, false)
            end
            text(x1 + bw + 6 * S + vw / 2, yy + 8 * S + bh / 2, value, 15 * S, WHITE, 0, 5, true)
        end
        y = y + 46 * S
        local sc = mp.get_property_number("sub-scale", 1) or 1
        local function set_scale(v)
            v = math.max(0.5, math.min(2.5, math.floor(v * 20 + 0.5) / 20))
            mp.set_property_number("sub-scale", v)
        end
        stepper(y, "Boyut", string.format("%%%d", math.floor(sc * 100 + 0.5)),
            function() set_scale(sc - 0.1) end, function() set_scale(sc + 0.1) end)
        y = y + 46 * S
        local sp = mp.get_property_number("sub-pos", 100) or 100
        local h = 100 - sp
        local function set_pos(v)
            mp.set_property_number("sub-pos", 100 - math.max(0, math.min(45, v)))
        end
        stepper(y, "Konum", h <= 0 and "En alt" or string.format("%%%d", h),
            function() set_pos(h - 3) end, function() set_pos(h + 3) end)
    end
end

-- İntro / özet / jenerik atlama aralıkları: uygulamadan (AniSkip) ve bölüm adlarından
local segments = {}

local function parse_skip_opt()
    local raw = mp.get_opt("torbank-skip") or ""
    for kind, a, b in raw:gmatch("(%a+):([%d%.]+)%-([%d%.]+)") do
        segments[#segments + 1] = { kind = kind, s = tonumber(a), e = tonumber(b) }
    end
end

local function chapter_segments()
    local list = mp.get_property_native("chapter-list") or {}
    local dur = mp.get_property_number("duration", 0) or 0
    for i, c in ipairs(list) do
        local t = (c.title or ""):lower()
        local kind = nil
        if t:find("intro") or t:find("opening") or t == "op" or t:find("^op%s") or t:find("açılış") then
            kind = "op"
        elseif t:find("recap") or t:find("previously") or t:find("özet") then
            kind = "recap"
        elseif t:find("credits") or t:find("ending") or t == "ed" or t:find("^ed%s") then
            kind = "ed"
        end
        if kind then
            local e = (list[i + 1] and list[i + 1].time) or dur
            if e > c.time + 5 then
                segments[#segments + 1] = { kind = kind, s = c.time, e = e }
            end
        end
    end
end

local SKIP_LABEL = { op = "İntroyu geç", recap = "Özeti geç", ed = "Jeneriği geç" }

local function current_segment(pos)
    for _, sg in ipairs(segments) do
        if pos >= sg.s and pos < sg.e - 1 then return sg end
    end
end

local function draw_skip(pos, controls_visible)
    local sg = current_segment(pos)
    if not sg or menu then return end
    local label = SKIP_LABEL[sg.kind] or "Geç"
    local bw, bh = (#label * 9 + 64) * S, 46 * S
    local x = W - bw - 36 * S
    local y = H - (controls_visible and 170 or 110) * S
    local over = button(x, y, bw, bh, function() mp.commandv("seek", tostring(sg.e), "absolute+exact") end)
    rrect(x, y, bw, bh, 12 * S, over and "FFFFFF" or "000000", over and 0 or 80)
    shape(rrect_path(x, y, bw, bh, 12 * S), "FFFFFF", 255, "\\bord" .. n(1.5 * S) .. "\\3c&HFFFFFF&\\3a&H40&")
    text(x + bw / 2, y + bh / 2, label .. "  ›", 18 * S, over and "000000" or WHITE, 0, 5, true)
end

-- Diziler: bölüm listesi (uygulama verir) ve jenerikte sonraki bölüme geçiş
local eps = nil            -- { cur = {sezon, bölüm}, list = {{sezon, bölüm, ad}, ...} }
local son_konusma = nil    -- altyazıdaki son konuşmanın bittiği an (sn)
local ep_season, ep_scroll = nil, 0
local cd = { start = nil, iptal = false, gitti = false }

-- Dublaj ayrı kopyadan: kaydırma yalnız o sese uygulanır, görüntünün kendi sesinde kalkar
local ses_kayma = tonumber(mp.get_opt("torbank-seskayma") or "")
if ses_kayma then
    mp.observe_property("current-tracks/audio/external", "native", function(_, ayri)
        if ayri ~= nil then mp.set_property_number("audio-delay", ayri and ses_kayma or 0) end
    end)
end

mp.observe_property("user-data/torbank/bolumler", "native", function(_, v)
    if not v or v == "" then return end
    local j = utils.parse_json(v)
    if type(j) == "table" and type(j.list) == "table" and #j.list > 0 then
        eps = j
        ep_season = (type(j.cur) == "table" and j.cur[1]) or j.list[1][1]
    end
end)
mp.observe_property("user-data/torbank/son_konusma", "number", function(_, v) son_konusma = v end)

-- UTF-8 karakterini bölmeden kısalt
local function kisalt(s, max)
    s = tostring(s or "")
    if #s <= max then return s end
    return s:sub(1, max):gsub("[\192-\255][\128-\191]*$", "") .. "…"
end

local function ep_label(it)
    local t = it[3]
    if type(t) ~= "string" or t == "" then t = "Bölüm " .. it[2] end
    return t
end

local function next_ep()
    if not eps or type(eps.cur) ~= "table" then return nil end
    for i, it in ipairs(eps.list) do
        if it[1] == eps.cur[1] and it[2] == eps.cur[2] then return eps.list[i + 1] end
    end
end

local function prev_ep()
    if not eps or type(eps.cur) ~= "table" then return nil end
    for i, it in ipairs(eps.list) do
        if it[1] == eps.cur[1] and it[2] == eps.cur[2] then return eps.list[i - 1] end
    end
end

-- Seçilen bölüme geç: uygulama bu oynatıcıyı kapatıp o bölümü açar
local function choose_ep(s, e)
    if cd.gitti then return end
    cd.gitti = true
    menu = nil
    mp.set_property_bool("pause", true)
    mp.set_property_native("user-data/torbank/sonraki", s * 10000 + e)
    -- uygulama yanıt vermezse yine de kapan
    mp.add_timeout(5, function() mp.command("quit") end)
end

-- Jeneriğin (sondaki isimlerin) başladığı an: anime / bölüm adlarından gelen
-- "ed" aralığı, yoksa altyazıdaki son konuşmadan biraz sonrası.
local function credits_start(dur)
    if not dur or dur < 300 then return nil end
    for _, sg in ipairs(segments) do
        if sg.kind == "ed" and sg.s > dur * 0.5 then return sg.s end
    end
    local t
    if son_konusma and son_konusma > 0 then
        t = math.max(son_konusma + 3, dur - 240)
    else
        t = dur - 20
    end
    return math.min(t, dur - 8)
end

-- Jenerikte "Sonraki bölüm" kartı: 3 saniye sayar, sonra geçer. Dönen: kart çizildi mi
local function draw_next(pos, dur, controls_visible)
    local nx = next_ep()
    if not nx or cd.gitti then return false end
    local cs = credits_start(dur)
    if not cs or pos < cs then
        cd.start = nil
        if cs and pos < cs - 5 then cd.iptal = false end
        return false
    end
    if cd.iptal or menu then
        cd.start = nil
        return false
    end
    local paused = mp.get_property_bool("pause", false)
    local left = 3
    if paused then
        cd.start = nil
    else
        cd.start = cd.start or now()
        left = 3 - (now() - cd.start)
        if left <= 0 then
            choose_ep(nx[1], nx[2])
            return true
        end
    end

    local cw, ch = 400 * S, 124 * S
    local x = W - cw - 36 * S
    local y = H - (controls_visible and 150 or 40) * S - ch
    geo.next = { x = x, y = y, w = cw, h = ch }
    rrect(x, y + 3 * S, cw, ch, 14 * S, "000000", 120)
    rrect(x, y, cw, ch, 14 * S, PANEL, 25)
    text(x + 20 * S, y + 24 * S, paused and "Sonraki bölüm" or ("Sonraki bölüm · " .. math.ceil(left) .. " sn"), 15 * S, DIM, 0, 4, true)
    text(x + 20 * S, y + 52 * S, kisalt(string.format("S%d · B%d  %s", nx[1], nx[2], ep_label(nx)), 44), 19 * S, WHITE, 0, 4, true)

    local by, bh = y + ch - 50 * S, 36 * S
    local pw = 190 * S
    local over_p = button(x + 20 * S, by, pw, bh, function() choose_ep(nx[1], nx[2]) end)
    rrect(x + 20 * S, by, pw, bh, bh / 2, WHITE, over_p and 0 or 70)
    if not paused then
        local f = math.max(0, math.min(1, (3 - left) / 3))
        rrect(x + 20 * S, by, pw * f, bh, bh / 2, WHITE, 0)
    end
    icon(I.play, x + 42 * S, by + bh / 2, 16 * S, "000000", 0)
    text(x + 58 * S, by + bh / 2, "Şimdi oynat", 16 * S, "000000", 0, 4, true)
    local iw = 110 * S
    local ix = x + 20 * S + pw + 12 * S
    local over_i = button(ix, by, iw, bh, function() cd.iptal = true end)
    rrect(ix, by, iw, bh, bh / 2, WHITE, over_i and 200 or 228)
    text(ix + iw / 2, by + bh / 2, "İptal", 16 * S, WHITE, 0, 5, false)
    return true
end

-- Çözünürlük seçimi: uygulama verir ({"asil":2160,"simdi":720,"bekle":0}), değişimi de o yapar
local boy = nil
mp.observe_property("user-data/torbank/boy", "native", function(_, v)
    local j = v and v ~= "" and utils.parse_json(v)
    boy = type(j) == "table" and type(j.asil) == "number" and j.asil > 480 and j or nil
end)

local function boy_adi(b)
    return b == 2160 and "4K" or (string.format("%d", b) .. "P")
end

local function draw_boy_menu(anchor_x, bottom_y)
    local items = {}
    for _, b in ipairs({ 2160, 1080, 720, 480 }) do
        if b <= boy.asil then items[#items + 1] = b end
    end
    local pw, ih, head = 230 * S, 42 * S, 46 * S
    local ph = head + #items * ih + 10 * S
    local px = math.max(20 * S, math.min(anchor_x - pw / 2, W - pw - 20 * S))
    local py = bottom_y - ph
    geo.menu = { x = px, y = py, w = pw, h = ph }
    rrect(px, py + 3 * S, pw, ph, 14 * S, "000000", 150)
    rrect(px, py, pw, ph, 14 * S, PANEL, 18)
    text(px + 20 * S, py + head / 2 + 2 * S, "Görüntü", 17 * S, DIM, 0, 4, true)
    for i, b in ipairs(items) do
        local y = py + head + (i - 1) * ih
        local on = b == boy.simdi
        local over = button(px + 6 * S, y, pw - 12 * S, ih, function()
            mp.set_property_native("user-data/torbank/boy_sec", b)
            menu = nil
        end)
        if over then rrect(px + 6 * S, y + 2 * S, pw - 12 * S, ih - 4 * S, 9 * S, WHITE, 225) end
        if on then icon(I.check, px + 28 * S, y + ih / 2, 18 * S, WHITE, 0) end
        local ad = boy_adi(b)
        if b == boy.bekle then ad = ad .. " · hazırlanıyor…" end
        text(px + 48 * S, y + ih / 2, ad, 18 * S, on and WHITE or "DCDCDC", 0, 4, on)
    end
end

local function season_list()
    local seen, list = {}, {}
    for _, it in ipairs(eps.list) do
        if not seen[it[1]] then
            seen[it[1]] = true
            list[#list + 1] = it[1]
        end
    end
    return list
end

local function draw_eps_menu(anchor_x, bottom_y)
    local items = {}
    for _, it in ipairs(eps.list) do
        if it[1] == ep_season then items[#items + 1] = it end
    end
    local pw, ih, head = 460 * S, 46 * S, 54 * S
    local maxn = math.max(3, math.floor((bottom_y - 110 * S - head) / ih))
    local shown = math.min(#items, maxn)
    ep_scroll = math.max(0, math.min(ep_scroll, #items - shown))
    local ph = head + shown * ih + 10 * S
    local px = math.max(20 * S, math.min(anchor_x - pw / 2, W - pw - 20 * S))
    local py = bottom_y - ph

    geo.menu = { x = px, y = py, w = pw, h = ph }
    rrect(px, py + 3 * S, pw, ph, 14 * S, "000000", 150)
    rrect(px, py, pw, ph, 14 * S, PANEL, 18)
    text(px + 20 * S, py + head / 2 + 2 * S, "Sezon " .. tostring(ep_season), 18 * S, WHITE, 0, 4, true)
    local seasons = season_list()
    if #seasons > 1 then
        local idx = 1
        for i, s in ipairs(seasons) do if s == ep_season then idx = i end end
        local bs = 34 * S
        for k, b in ipairs({ { -1, "‹" }, { 1, "›" } }) do
            local bx = px + pw - 16 * S - (3 - k) * (bs + 8 * S) + 8 * S
            local by = py + (head - bs) / 2
            local target = seasons[idx + b[1]]
            local over = target and button(bx, by, bs, bs, function()
                ep_season = target
                ep_scroll = 0
            end)
            rrect(bx, by, bs, bs, bs / 2, WHITE, target and (over and 200 or 228) or 245)
            text(bx + bs / 2, by + bs / 2 - 1 * S, b[2], 22 * S, target and WHITE or DIM, 0, 5, true)
        end
    end

    local cur = type(eps.cur) == "table" and eps.cur or {}
    for i = 1, shown do
        local it = items[i + ep_scroll]
        local y = py + head + (i - 1) * ih
        local on = it[1] == cur[1] and it[2] == cur[2]
        local over = button(px + 6 * S, y, pw - 12 * S, ih, function()
            if on then menu = nil else choose_ep(it[1], it[2]) end
        end)
        if over then rrect(px + 6 * S, y + 2 * S, pw - 12 * S, ih - 4 * S, 9 * S, WHITE, 225) end
        if on then icon(I.play, px + 28 * S, y + ih / 2, 14 * S, WHITE, 0) end
        text(px + 48 * S, y + ih / 2, kisalt(it[2] .. ". " .. ep_label(it), 46), 17 * S, on and WHITE or "DCDCDC", 0, 4, on)
    end
    -- kaydırma çubuğu (tekerlekle kayar)
    if #items > shown then
        local th = shown * ih
        local bh = math.max(24 * S, th * shown / #items)
        local by = py + head + (th - bh) * ep_scroll / (#items - shown)
        rrect(px + pw - 8 * S, by, 3 * S, bh, 1.5 * S, WHITE, 140)
    end
end

local function render()
    out = {}
    buttons = {}
    geo = {}

    local dims = mp.get_property_native("osd-dimensions")
    if dims and dims.w and dims.w > 0 then
        W, H = dims.w, dims.h
    end
    S = math.max(0.75, math.min(2.2, math.min(W / 1280, H / 760)))
    ov.res_x, ov.res_y = W, H

    local paused = mp.get_property_bool("pause", false)
    local buffering = mp.get_property_bool("paused-for-cache", false) or mp.get_property_bool("seeking", false)
    local pos = mp.get_property_number("time-pos", 0) or 0
    local dur = mp.get_property_number("duration", 0) or 0

    -- yükleniyor: sadece gerçekten beklerken (yarım saniyeden uzun sürerse)
    local waiting = mp.get_property_bool("paused-for-cache", false)
        or (mp.get_property_bool("core-idle", false) and not paused)
    if waiting then
        wait_since = wait_since or now()
    else
        wait_since = nil
    end
    local loading = wait_since ~= nil and now() - wait_since > 0.6
    if loading then
        local pct = mp.get_property_number("cache-buffering-state")
        local t = "Yükleniyor"
        if pct and pct > 0 and pct < 100 then t = t .. "  %" .. math.floor(pct) end
        local bw = 200 * S
        rrect(W / 2 - bw / 2, H / 2 - 26 * S, bw, 52 * S, 26 * S, "000000", 90)
        text(W / 2, H / 2, t, 20 * S, WHITE, 0, 5, false)
    end

    local vis = visible()
    geo.next = nil
    if not draw_next(pos, dur, vis) then draw_skip(pos, vis) end
    if vis ~= sub_lifted then
        sub_lifted = vis
        mp.set_property_number("sub-margin-y", vis and 150 or 34)
    end
    if not vis then
        local data = table.concat(out, "\n")
        if data ~= last_data then
            ov.data = data
            ov:update()
            last_data = data
        end
        return
    end

    -- üst: geri + başlık
    gradient(0, 150 * S, true)
    local bx, by, bs = 26 * S, 22 * S, 46 * S
    local over_back = button(bx, by, bs, bs, go_back)
    circle(bx + bs / 2, by + bs / 2, bs / 2, over_back and "FFFFFF" or "000000", over_back and 40 or 110)
    icon(I.arrow, bx + bs / 2, by + bs / 2, 24 * S, over_back and "000000" or WHITE, 0)
    local title = mp.get_property("media-title", "") or ""
    if #title > 90 then title = title:sub(1, 88) .. "…" end
    text(bx + bs + 16 * S, by + bs / 2, title, 22 * S, WHITE, 0, 4, true)

    -- orta: duraklatıldıysa büyük oynat
    if paused and not loading and not menu then
        local r = 44 * S
        local over = hit(W / 2 - r, H / 2 - r, r * 2, r * 2)
        circle(W / 2, H / 2, r, "000000", over and 60 or 100)
        icon(I.play, W / 2 + 3 * S, H / 2, 40 * S, WHITE, 0)
    end

    -- alt
    gradient(H - 240 * S, 240 * S, false)

    local m = 32 * S
    local sy = H - 92 * S
    local sw = W - 2 * m
    if not canli then
        local seek_hover = hit(m - 4 * S, sy - 14 * S, sw + 8 * S, 28 * S) or drag == "seek"
        buttons[#buttons + 1] = { x = m - 4 * S, y = sy - 14 * S, w = sw + 8 * S, h = 28 * S, kind = "seek" }
        geo.seek = { x = m, w = sw }
        local th = (seek_hover and 6 or 4) * S
        rrect(m, sy - th / 2, sw, th, th / 2, WHITE, 190)
        if dur > 0 then
            local cache = mp.get_property_native("demuxer-cache-state")
            local cend = cache and cache["cache-end"]
            if cend and cend > pos then
                local cf = math.min(1, cend / dur)
                rrect(m, sy - th / 2, sw * cf, th, th / 2, WHITE, 150)
            end
            local f = math.max(0, math.min(1, pos / dur))
            rrect(m, sy - th / 2, sw * f, th, th / 2, WHITE, 0)
            if seek_hover then
                circle(m + sw * f, sy, 8 * S, WHITE, 0)
                -- imleç zamanı
                local hx = math.max(m, math.min(m + sw, mouse.x))
                local ht = (hx - m) / sw * dur
                local label = fmt(ht)
                local lw = (#label * 10 + 24) * S
                rrect(hx - lw / 2, sy - 50 * S, lw, 30 * S, 8 * S, PANEL, 20)
                text(hx, sy - 35 * S, label, 16 * S, WHITE, 0, 5, true)
            end
        end
    end

    -- kontrol satırı
    local cy = H - 46 * S
    local isz = 26 * S
    local hit_w = 46 * S
    local function ctl(x, ic, action, size)
        local over = button(x - hit_w / 2, cy - hit_w / 2, hit_w, hit_w, action)
        if over then circle(x, cy, hit_w / 2, WHITE, 215) end
        icon(ic, x, cy, size or isz, WHITE, 0)
        return over
    end

    local x = m + hit_w / 2 - 6 * S
    ctl(x, paused and I.play or I.pause, toggle_pause, 28 * S)
    x = x + 54 * S
    if not canli then
        ctl(x, I.back10, function() seek_rel(-10) end, 22 * S)
        x = x + 50 * S
        ctl(x, I.fwd10, function() seek_rel(10) end, 22 * S)
        x = x + 54 * S
    end

    local muted = mp.get_property_bool("mute", false)
    local vol = mp.get_property_number("volume", 100) or 100
    ctl(x, muted and I.mute or I.vol, function() mp.set_property_bool("mute", not muted) end)
    local vx, vw = x + 30 * S, 96 * S
    buttons[#buttons + 1] = { x = vx - 6 * S, y = cy - 14 * S, w = vw + 12 * S, h = 28 * S, kind = "vol" }
    geo.vol = { x = vx, w = vw }
    local vf = muted and 0 or math.min(1, vol / 100)
    rrect(vx, cy - 2 * S, vw, 4 * S, 2 * S, WHITE, 190)
    rrect(vx, cy - 2 * S, vw * vf, 4 * S, 2 * S, WHITE, 0)
    if hit(vx - 6 * S, cy - 14 * S, vw + 12 * S, 28 * S) or drag == "vol" then
        circle(vx + vw * vf, cy, 7 * S, WHITE, 0)
    end

    local tx = vx + vw + 26 * S
    local ttext = fmt(pos) .. "  /  " .. fmt(dur)
    if canli then
        circle(tx + 5 * S, cy, 5 * S, "3030E0", 0)
        tx, ttext = tx + 18 * S, "CANLI"
    end
    text(tx, cy, ttext, 18 * S, WHITE, 0, 4, canli)

    -- sağ taraf
    local rx = W - m - hit_w / 2 + 6 * S
    ctl(rx, fs and I.fs_off or I.fs_on, function() set_fs(not fs) end, 24 * S)
    rx = rx - 54 * S
    local audio_x = rx
    ctl(rx, I.audio, function() menu = (menu == "audio") and nil or "audio" end, 24 * S)
    rx = rx - 54 * S
    local sub_x = rx
    ctl(rx, I.sub, function() menu = (menu == "sub") and nil or "sub" end, 26 * S)
    local sid = mp.get_property_native("sid")
    if sid and sid ~= "no" and sid ~= false then
        rrect(rx - 9 * S, cy + 18 * S, 18 * S, 3 * S, 1.5 * S, WHITE, 0)
    end
    -- çözünürlük
    local boy_x = nil
    if boy then
        local bekler = boy.bekle and boy.bekle > 0 and boy.bekle ~= boy.simdi
        local pw, ph = (bekler and 84 or 70) * S, 38 * S
        local px = rx - hit_w / 2 - 12 * S - pw
        boy_x = px + pw / 2
        local over = button(px, cy - ph / 2, pw, ph, function()
            if menu == "boy" then menu = nil else menu = "boy" end
        end)
        rrect(px, cy - ph / 2, pw, ph, ph / 2, WHITE, (over or menu == "boy") and 200 or 228)
        text(boy_x, cy, boy_adi(bekler and boy.bekle or boy.simdi) .. (bekler and "…" or ""), 16 * S, WHITE, 0, 5, true)
        rx = px + hit_w / 2 + 2 * S
    end
    -- dizi: bölüm seçici
    local eps_x = nil
    if eps then
        local pw, ph = 128 * S, 38 * S
        local px = rx - hit_w / 2 - 12 * S - pw
        eps_x = px + pw / 2
        local over = button(px, cy - ph / 2, pw, ph, function()
            if menu == "eps" then
                menu = nil
            else
                menu = "eps"
                ep_season = (type(eps.cur) == "table" and eps.cur[1]) or ep_season
                local i = 0
                for _, it in ipairs(eps.list) do
                    if it[1] == ep_season then
                        i = i + 1
                        if type(eps.cur) == "table" and it[2] == eps.cur[2] then ep_scroll = i - 3 end
                    end
                end
            end
        end)
        rrect(px, cy - ph / 2, pw, ph, ph / 2, WHITE, (over or menu == "eps") and 200 or 228)
        icon(I.eps, px + 24 * S, cy, 20 * S, WHITE, 0)
        text(px + 42 * S, cy, "Bölümler", 16 * S, WHITE, 0, 4, true)
        -- önceki / sonraki bölüm
        local nx, pv = next_ep(), prev_ep()
        local bx = px - 10 * S - hit_w / 2
        if nx then
            ctl(bx, I.next, function() choose_ep(nx[1], nx[2]) end, 22 * S)
            bx = bx - 50 * S
        end
        if pv then
            ctl(bx, I.prev, function() choose_ep(pv[1], pv[2]) end, 22 * S)
        end
    end

    if menu == "eps" and eps and eps_x then
        draw_eps_menu(eps_x, sy - 28 * S)
    elseif menu == "boy" and boy and boy_x then
        draw_boy_menu(boy_x, sy - 28 * S)
    elseif menu == "sub" or menu == "audio" then
        draw_menu(menu, menu == "sub" and sub_x or audio_x, sy - 28 * S)
    end

    local data = table.concat(out, "\n")
    if data ~= last_data then
        ov.data = data
        ov:update()
        last_data = data
    end
end

---------------------------------------------------------------- girdi

local function find_button(x, y)
    -- menü öğeleri en son eklendi; sondan başa ara
    for i = #buttons, 1, -1 do
        local b = buttons[i]
        if x >= b.x and x <= b.x + b.w and y >= b.y and y <= b.y + b.h then
            return b
        end
    end
end

local function on_click(e)
    if e.event == "down" then
        last_move = now()
        local b = find_button(mouse.x, mouse.y)
        if menu and geo.menu then
            local g = geo.menu
            local inside = mouse.x >= g.x and mouse.x <= g.x + g.w and mouse.y >= g.y and mouse.y <= g.y + g.h
            if not inside and not (b and b.action) then
                menu = nil
                render()
                return
            end
        end
        if b and b.kind == "seek" and geo.seek then
            drag = "seek"
            seek_to_x(mouse.x, geo.seek.x, geo.seek.w, false)
        elseif b and b.kind == "vol" and geo.vol then
            drag = "vol"
            vol_to_x(mouse.x, geo.vol.x, geo.vol.w)
        elseif b and b.action then
            b.action()
        elseif not b then
            toggle_pause()
        end
        render()
    elseif e.event == "up" then
        if drag == "seek" and geo.seek then
            seek_to_x(mouse.x, geo.seek.x, geo.seek.w, true)
        end
        drag = nil
        render()
    end
end

mp.add_forced_key_binding("MBTN_LEFT", "tb-click", on_click, { complex = true })
mp.add_forced_key_binding("MBTN_LEFT_DBL", "tb-dbl", function()
    local b = find_button(mouse.x, mouse.y)
    if not b then set_fs(not fs) end
end)
mp.add_forced_key_binding("WHEEL_UP", "tb-wup", function()
    if menu == "eps" then ep_scroll = ep_scroll - 1 render() else mp.commandv("add", "volume", "5") end
end)
mp.add_forced_key_binding("WHEEL_DOWN", "tb-wdn", function()
    if menu == "eps" then ep_scroll = ep_scroll + 1 render() else mp.commandv("add", "volume", "-5") end
end)
mp.add_forced_key_binding("ESC", "tb-esc", function()
    if menu then menu = nil
    elseif fs then set_fs(false)
    else go_back() end
    render()
end)
mp.add_forced_key_binding("f", "tb-fs", function() set_fs(not fs) end)
mp.add_forced_key_binding("SPACE", "tb-space", function() toggle_pause() last_move = now() end)
mp.add_forced_key_binding("RIGHT", "tb-right", function() seek_rel(10) last_move = now() end, { repeatable = true })
mp.add_forced_key_binding("LEFT", "tb-left", function() seek_rel(-10) last_move = now() end, { repeatable = true })
mp.add_forced_key_binding("UP", "tb-up", function() mp.commandv("add", "volume", "5") end, { repeatable = true })
mp.add_forced_key_binding("DOWN", "tb-down", function() mp.commandv("add", "volume", "-5") end, { repeatable = true })
mp.add_forced_key_binding("m", "tb-mute", function() mp.commandv("cycle", "mute") end)

mp.observe_property("mouse-pos", "native", function(_, p)
    if not p then return end
    mp.msg.trace("mouse " .. tostring(p.x) .. "," .. tostring(p.y) .. " hover=" .. tostring(p.hover))
    local moved = (p.x ~= mouse.x or p.y ~= mouse.y)
    mouse.x, mouse.y = p.x, p.y
    -- gömülü modda imleci uygulama iletiyor; hover bilgisine güvenme
    mouse.inside = p.x >= 0 and p.y >= 0
    if moved then
        last_move = now()
        if drag == "seek" and geo.seek then
            seek_to_x(mouse.x, geo.seek.x, geo.seek.w, false)
        elseif drag == "vol" and geo.vol then
            vol_to_x(mouse.x, geo.vol.x, geo.vol.w)
        end
    end
end)

-- uygulama: imleç oynatıcı alanından çıktı
mp.register_script_message("tb-mouse-leave", function()
    mouse.inside = false
    last_move = 0
end)

mp.observe_property("fullscreen", "bool", function(_, v)
    if not embedded and v ~= nil then fs = v end
end)

-- Dosyanın içinde Türkçe altyazı varsa onu seç: videoyla birlikte gelir,
-- zamanlaması kesin doğrudur (dışarıdan bulunan altyazı başka kopyadan olabilir).
local function prefer_embedded_tr()
    local kapali = mp.get_property("options/sid") == "no" -- altyazı ayarlardan kapalı
    local cur = mp.get_property_native("current-tracks/sub")
    if cur and not turkce_alt(cur) then
        mp.set_property("sid", "no")
        cur = nil
    end
    if kapali then return end
    -- Türkçe dublajla izleniyor: Türkçe ses gerçekten çalıyorsa altyazı açılmaz
    if mp.get_opt("torbank-dublaj") == "1" and is_tr(mp.get_property("current-tracks/audio/lang")) then return end
    -- yalnız tabela/yabancı replik taşıyan iz (her dosyada "forced" işaretli olmuyor)
    local eksik = function(t)
        local ad = (t.title or ""):lower()
        return t.forced or ad:find("forced") or ad:find("sign") or ad:find("song") or ad:find("zorunlu")
    end
    if cur and not cur.external and is_tr(cur.lang) and not eksik(cur) then return end
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == "sub" and not t.external and not eksik(t) and is_tr(t.lang) then
            mp.set_property_number("sid", t.id)
            return
        end
    end
end

mp.register_event("file-loaded", function()
    last_move = now()
    -- çözünürlük değişti: aynı film, aralıklar geçerli (küçük yayında bölüm adları yok)
    if not mp.get_property_native("user-data/torbank/yayin") then
        segments = {}
        parse_skip_opt()
        chapter_segments()
    end
    mp.set_property_native("user-data/torbank/el_kayma", 0)
    prefer_embedded_tr()
end)

do
    local wid = mp.get_property_number("options/wid", -1)
    embedded = wid ~= nil and wid > 0
    if embedded then mp.set_property_native("user-data/torbank/fs", 0) end
end

-- Hata olursa arayüz donmasın: yakala, kaydet, ekranda göster
local last_err = nil
local function safe_render()
    local ok, err = pcall(render)
    if not ok then
        if err ~= last_err then
            mp.msg.error("torbank-osc: " .. tostring(err))
            last_err = err
        end
        mp.osd_message("Oynatıcı arayüzü hatası: " .. tostring(err), 5)
    end
end

last_move = now()
mp.add_periodic_timer(1 / 20, safe_render)
