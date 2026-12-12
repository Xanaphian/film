-- Watch Naphian: altyazıyı sese göre otomatik eşitleme.
--
-- Ses, ayrı bir dalda (asplit) bant geçiren süzgeç + silencedetect ile
-- dinlenir; duyulan sese dokunulmaz. silencedetect'in günlüğe yazdığı
-- sessizlik başlangıç/bitişleri konuşma aralıklarını verir. Seçili harici
-- altyazının satırları bu aralıklarla karşılaştırılır; en iyi uyan kaydırma
-- (ve gerekirse 23.976/25 fps hız farkı) sub-delay / sub-speed olarak uygulanır.
-- Son birkaç dakikaya bakarak düzenli tekrarlandığı için zamanla artan kayma da düzelir.

local msg = require "mp.msg"

local RES = 0.1          -- karşılaştırma çözünürlüğü (sn)
local WINDOW = 420       -- en çok son 7 dakikaya bak
local MIN_COVER = 75     -- en az bu kadar dinlenmiş ses
local MIN_CUES = 12
local EVERY = 20         -- bu kadar saniyede bir yeniden değerlendir
local RANGE = 120        -- ± arama aralığı (sn)
local SPEEDS = { 1.0, 25 / 23.976, 23.976 / 25 }

-- Ses seviyesi yapımdan yapıma değiştiği için üç farklı eşikle dinlenir; her dalın
-- zaman damgası büyük bir sabitle kaydırılarak günlükte hangisinden geldiği ayrılır.
local THRESHOLDS = { -26, -34, -42 }
local SHIFT = 100000
local function build_filter()
    local parts = {}
    local labels = {}
    for i, th in ipairs(THRESHOLDS) do
        labels[#labels + 1] = "[tbx" .. i .. "]"
        local shift = (i - 1) * SHIFT
        parts[#parts + 1] = "[tbx" .. i .. "]" .. (shift > 0 and ("asetpts=PTS+" .. shift .. "/TB,") or "")
            .. "silencedetect=n=" .. th .. "dB:d=0.25,anullsink"
    end
    return "@tbsync:lavfi=[asplit[tbo][tbx];[tbx]highpass=f=200,lowpass=f=3500,asplit=" .. #THRESHOLDS
        .. table.concat(labels) .. ";" .. table.concat(parts, ";") .. ";[tbo]anull]"
end
local FILTER = build_filter()

local st = {
    dets = {},          -- her eşik için { silences = {{a,b}}, open = başlangıç }
    covers = {},        -- {a, b} dinlenmiş aralıklar
    cover_start = nil,
    cues = nil, cue_path = nil,
    last_eval = -1e9,
    applied_delay = nil, applied_speed = nil,
    manual = false,
    enabled = true,
    sunucu = {},        -- sunucunun sesle eşitlediği altyazı dosyaları (bunlara dokunulmaz)
    bekle = {},         -- sunucunun şu an dinlediği dosyalar: iki eşitleyici birbirini bozmasın
}

local function set_state(s)
    mp.set_property_native("user-data/torbank/autosync", s)
end

local function now()
    return mp.get_property_number("playback-time")
end

---------------------------------------------------------------- altyazı dosyası

local function parse_time(h, m, s, ms)
    return tonumber(h) * 3600 + tonumber(m) * 60 + tonumber(s) + tonumber(ms) / (10 ^ #ms)
end

local function load_cues(path)
    local f = io.open(path, "rb")
    if not f then return nil end
    local data = f:read("*a")
    f:close()
    local cues = {}
    for h1, m1, s1, ms1, h2, m2, s2, ms2 in data:gmatch(
        "(%d+):(%d%d):(%d%d)[,%.](%d+)%s*%-%->%s*(%d+):(%d%d):(%d%d)[,%.](%d+)") do
        local a, b = parse_time(h1, m1, s1, ms1), parse_time(h2, m2, s2, ms2)
        if b > a and b - a < 15 then cues[#cues + 1] = { a, b } end
    end
    -- VTT'de saat kısmı olmayabilir (mm:ss.mmm)
    if #cues == 0 then
        for m1, s1, ms1, m2, s2, ms2 in data:gmatch("(%d%d):(%d%d)%.(%d+)%s*%-%->%s*(%d%d):(%d%d)%.(%d+)") do
            local a, b = parse_time(0, m1, s1, ms1), parse_time(0, m2, s2, ms2)
            if b > a then cues[#cues + 1] = { a, b } end
        end
    end
    table.sort(cues, function(x, y) return x[1] < y[1] end)
    return cues
end

local function current_sub_file()
    local sid = mp.get_property_native("sid")
    if not sid or sid == false then return nil end
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == "sub" and t.id == sid then
            return t.external and t["external-filename"] or nil
        end
    end
    return nil
end

---------------------------------------------------------------- dinleme

local function close_cover(t)
    if st.cover_start and t and t > st.cover_start + 1 then
        st.covers[#st.covers + 1] = { st.cover_start, t }
    end
    st.cover_start = nil
    for _, d in pairs(st.dets) do d.open = nil end
end

local function det(k)
    if not st.dets[k] then st.dets[k] = { silences = {}, open = nil } end
    return st.dets[k]
end

-- Kaydırılmış zaman damgasından eşik sırasını ve gerçek zamanı çıkar
local function split_time(v)
    local k = math.floor((v + SHIFT / 2) / SHIFT)
    return k + 1, v - k * SHIFT
end

local function on_log(e)
    if e.prefix ~= "ffmpeg" or not st.enabled then return end
    local s = e.text:match("silence_start: (%-?[%d%.e%+]+)")
    if s then
        local k, t = split_time(tonumber(s) or 0)
        det(k).open = t
        return
    end
    local en, du = e.text:match("silence_end: (%-?[%d%.e%+]+) | silence_duration: ([%d%.e%+]+)")
    if en then
        local k, t = split_time(tonumber(en) or 0)
        local d = det(k)
        local a = d.open or (t - (tonumber(du) or 0))
        d.silences[#d.silences + 1] = { a, t }
        d.open = nil
    end
end

---------------------------------------------------------------- hizalama

-- Pencere için +1 (konuşma) / -1 (sessizlik) / 0 (dinlenmedi) dizisinin önek toplamı
local function build_prefix(w0, w1, t, d)
    local n = math.floor((w1 - w0) / RES)
    local v = {}
    for i = 1, n do v[i] = 0 end
    local function fill(a, b, val, only_covered)
        local i0 = math.max(1, math.floor((a - w0) / RES) + 1)
        local i1 = math.min(n, math.floor((b - w0) / RES))
        for i = i0, i1 do
            if not only_covered or v[i] ~= 0 then v[i] = val end
        end
    end
    local covers = {}
    for _, c in ipairs(st.covers) do covers[#covers + 1] = c end
    if st.cover_start then covers[#covers + 1] = { st.cover_start, t } end
    local covered = 0
    for _, c in ipairs(covers) do
        fill(c[1], c[2], 1, false)
    end
    local sils = {}
    for _, s in ipairs(d.silences) do sils[#sils + 1] = s end
    if d.open then sils[#sils + 1] = { d.open, t } end
    for _, s in ipairs(sils) do fill(s[1], s[2], -1, true) end
    local p = { [0] = 0 }
    local speech = 0
    for i = 1, n do
        p[i] = p[i - 1] + v[i]
        if v[i] ~= 0 then covered = covered + 1 end
        if v[i] == 1 then speech = speech + 1 end
    end
    return p, n, covered * RES, speech * RES
end

local function score_at(p, n, w0, cues, speed, off)
    local sum = 0
    for _, c in ipairs(cues) do
        local a = c[1] * speed + off
        local b = c[2] * speed + off
        local i0 = math.floor((a - w0) / RES)
        local i1 = math.floor((b - w0) / RES)
        if i1 > 0 and i0 < n then
            if i0 < 0 then i0 = 0 end
            if i1 > n then i1 = n end
            sum = sum + p[i1] - p[i0]
        end
    end
    return sum
end

-- Bir eşiğin konuşma dizisi için en iyi hız/kaydırmayı ve güvenini (z) bulur
local function best_for(d, w0, w1, t)
    local p, n, covered, speech = build_prefix(w0, w1, t, d)
    if covered < MIN_COVER or speech < 15 or speech > covered - 10 then return nil end
    local best = { score = -1e18 }
    local total, count, sq = 0, 0, 0
    for _, sp in ipairs(SPEEDS) do
        -- Bu hızda ham satırları pencereye yaklaştıran merkez kaydırma
        local center = (w0 + w1) / 2
        local base = center - center * sp
        local sub = {}
        for _, c in ipairs(st.cues) do
            local a = c[1] * sp
            if a + base + RANGE + 20 >= w0 and a + base - RANGE - 20 <= w1 then sub[#sub + 1] = c end
        end
        if #sub >= MIN_CUES then
            local o = base - RANGE
            while o <= base + RANGE do
                local s = score_at(p, n, w0, sub, sp, o)
                total, count, sq = total + s, count + 1, sq + s * s
                if s > best.score then best = { score = s, speed = sp, off = o, cues = sub } end
                o = o + 0.2
            end
        end
    end
    if not best.speed then return nil end
    local o = best.off - 0.3
    while o <= best.off + 0.3 do
        local s = score_at(p, n, w0, best.cues, best.speed, o)
        if s > best.score then best.score, best.off = s, o end
        o = o + 0.02
    end
    local mean = total / count
    local sd = math.sqrt(math.max(1e-9, sq / count - mean * mean))
    best.z = (best.score - mean) / sd
    best.p, best.n = p, n
    return best
end

local function evaluate(t)
    local w1 = t
    local w0 = math.max(0, t - WINDOW)
    local best
    for k = 1, #THRESHOLDS do
        local d = st.dets[k]
        local b = d and best_for(d, w0, w1, t)
        if b then
            msg.verbose(string.format("autosync t=%.0f th=%d speed=%.4f off=%.2f z=%.1f", t, THRESHOLDS[k], b.speed,
                b.off, b.z))
            if not best or b.z > best.z then best = b end
        end
    end
    if not best or best.z < 4.5 then
        set_state("listening")
        return
    end
    local cur_speed = mp.get_property_number("sub-speed") or 1
    local cur_delay = mp.get_property_number("sub-delay") or 0
    local cur_score = score_at(best.p, best.n, w0, st.cues, cur_speed, cur_delay)
    -- Mevcut ayar neredeyse en iyisi kadar iyiyse dokunma (titreşmesin)
    local gain = (best.score - cur_score) / math.max(1, math.abs(best.score))
    local moved = math.abs(best.off - cur_delay) > 0.25 or math.abs(best.speed - cur_speed) > 1e-3
    if moved and gain > 0.04 then
        st.applied_delay, st.applied_speed = best.off, best.speed
        mp.set_property_number("sub-speed", best.speed)
        mp.set_property_number("sub-delay", best.off)
        mp.osd_message(string.format("Altyazı sese göre eşitlendi (%+.1f sn)", best.off), 2.5)
    end
    set_state(string.format("ok:%+.1f", mp.get_property_number("sub-delay") or 0))
end

local function tick()
    if not st.enabled or st.manual then return end
    if mp.get_property_native("pause") then return end
    local t = now()
    if not t then return end
    if not st.cover_start then st.cover_start = t end
    local path = current_sub_file()
    if path ~= st.cue_path then
        st.cue_path = path
        st.cues = path and load_cues(path) or nil
        st.last_eval = -1e9
        if path then
            -- Yeni altyazı: önceki elle/otomatik ayar bunun için geçerli değil
            st.applied_delay, st.applied_speed = mp.get_property_number("sub-delay") or 0, nil
        end
    end
    if path and st.sunucu[path] then
        -- sunucu bütün sesi dinleyip parça parça oturttu; buradaki tek kaydırmalı
        -- yöntem ondan iyi olamaz
        set_state("sunucu")
        return
    end
    if path and st.bekle[path] then
        set_state("listening")
        return
    end
    if not st.cues or #st.cues < MIN_CUES then
        set_state(path and "nosub" or "")
        return
    end
    if t - st.last_eval >= EVERY or t < st.last_eval then
        st.last_eval = t
        evaluate(t)
    end
end

-- Kullanıcı elle senkron ayarlarsa (menüden) otomatiği bu altyazı için durdur
local function on_delay(_, v)
    if v == nil then return end
    local expected = st.applied_delay or 0
    if math.abs(v - expected) > 0.01 and not st.manual then
        st.manual = true
        set_state("manual")
    end
end

mp.observe_property("sub-delay", "number", on_delay)

mp.observe_property("sid", "native", function()
    st.manual = false
end)

mp.register_event("seek", function() close_cover(now()) end)
mp.register_event("playback-restart", function() st.cover_start = now() end)
mp.observe_property("pause", "bool", function(_, p)
    if p then close_cover(now()) end
end)

-- user-data/torbank/autosync_off = true ise kapalı
mp.observe_property("user-data/torbank/autosync_off", "native", function(_, v)
    st.enabled = not v
end)

mp.register_script_message("torbank-autosync", function(arg, path)
    if (arg == "bekle" or arg == "birak") and path then
        st.bekle[path] = arg == "bekle" or nil
        return
    end
    if arg == "sunucu" and path then
        -- dosya sunucuda düzeltilip yeniden yüklendi: önceki yerel kaydırmayı geri al
        st.sunucu[path] = true
        if current_sub_file() == path and not st.manual then
            mp.set_property_number("sub-speed", 1)
            mp.set_property_number("sub-delay", 0)
            st.applied_delay, st.applied_speed = 0, nil
        end
        st.cue_path = nil
        set_state("sunucu")
        return
    end
    if arg == "on" then
        st.manual = false
        st.applied_delay = mp.get_property_number("sub-delay") or 0
        st.last_eval = -1e9
        set_state("listening")
    elseif arg == "off" then
        st.manual = true
        set_state("manual")
    end
end)

if (mp.get_opt("torbank-autosync") or "yes") ~= "no" then
    mp.commandv("af", "add", FILTER)
    mp.enable_messages("v")
    mp.register_event("log-message", on_log)
    mp.add_periodic_timer(1.0, tick)
else
    st.enabled = false
end
