"""Windows uygulamasının içine konacak oynatıcı paketini hazırlar (src/oynatici.rs).

Resmî mpv derlemesini indirir, sağlamasını denetler, yanına Visual C++ çalışma
kitaplıklarını koyar (kurulu olmayan bilgisayarlarda da açılsın) ve tek zip yapar.
Kullanım: python assets/oynatici-hazirla.py [hazır indirilmiş mpv.zip]
"""
import hashlib
import io
import os
import sys
import urllib.request
import zipfile

SURUM = "v0.42.0"
DOSYA = f"mpv-{SURUM}-x86_64-pc-windows-msvc.zip"
SHA256 = "8dd69cbab079086765fa5d873c09513b2834b85d146c1301718a757e8c0595ef"
KITAPLIK = ("msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll")
CIKTI = os.path.join("target", "oynatici", "mpv-windows.zip")

if len(sys.argv) > 1:
    with open(sys.argv[1], "rb") as f:
        veri = f.read()
else:
    with urllib.request.urlopen(f"https://github.com/mpv-player/mpv/releases/download/{SURUM}/{DOSYA}", timeout=300) as r:
        veri = r.read()
if hashlib.sha256(veri).hexdigest() != SHA256:
    sys.exit("mpv dosyasının sağlaması tutmuyor")

os.makedirs(os.path.dirname(CIKTI), exist_ok=True)
sistem = os.path.join(os.environ["SystemRoot"], "System32")
with zipfile.ZipFile(io.BytesIO(veri)) as kaynak, zipfile.ZipFile(CIKTI, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
    for ad in ("mpv.exe", "vulkan-1.dll"):
        z.writestr(ad, kaynak.read(ad))
    for ad in KITAPLIK:
        with open(os.path.join(sistem, ad), "rb") as f:
            icerik = f.read()
        bas = int.from_bytes(icerik[60:64], "little")
        if icerik[bas + 4:bas + 6] != b"\x64\x86":
            sys.exit(f"{ad} 64 bit değil")
        z.writestr(ad, icerik)
print(CIKTI, os.path.getsize(CIKTI))
