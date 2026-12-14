"""SideStore kaynağı (sidestore.json) üretir: ios.yml yeni sürümde çağırır.

  python3 sidestore_kaynak.py WatchNaphian-0.9.18.ipa Xanaphian/film 0.9.18 > sidestore.json

SideStore sürümü, boyutu, özeti ve izinleri indirdiği .ipa ile karşılaştırır, uymazsa
kurmaz. Bu yüzden hepsi elle yazılmaz, .ipa'nın içinden okunur. Dosya her release'e
eklenir; kaynak adresi sabittir: .../releases/latest/download/sidestore.json
"""

import datetime
import hashlib
import json
import os
import plistlib
import re
import sys
import zipfile


def kaynak(ipa: str, repo: str, surum: str) -> dict:
    with zipfile.ZipFile(ipa) as z:
        bilgi = [plistlib.loads(z.read(n)) for n in z.namelist()
                 if re.fullmatch(r"Payload/[^/]+\.app/(PlugIns/[^/]+\.appex/)?Info\.plist", n)]
    ana = next(b for b in bilgi if b.get("CFBundlePackageType") == "APPL")
    if ana["CFBundleShortVersionString"] != surum:
        sys.exit(f"IPA sürümü {ana['CFBundleShortVersionString']}, beklenen {surum}")
    with open(ipa, "rb") as f:
        ozet = hashlib.sha256(f.read()).hexdigest()
    simge = f"https://raw.githubusercontent.com/{repo}/main/mobil/assets/logo.png"
    return {
        "name": "Watch Naphian",
        "identifier": ana["CFBundleIdentifier"] + ".kaynak",
        "iconURL": simge,
        "tintColor": "#0A0A0C",
        "apps": [{
            "name": "Watch Naphian",
            "bundleIdentifier": ana["CFBundleIdentifier"],
            "developerName": "Naphian",
            "localizedDescription": "Watch Naphian iPhone uygulaması.",
            "iconURL": simge,
            "tintColor": "#0A0A0C",
            "category": "entertainment",
            "versions": [{
                "version": surum,
                "buildVersion": ana["CFBundleVersion"],
                "date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                "localizedDescription": f"Sürüm {surum}",
                "downloadURL": f"https://github.com/{repo}/releases/download/v{surum}/{os.path.basename(ipa)}",
                "size": os.path.getsize(ipa),
                "sha256": ozet,
                "minOSVersion": ana["MinimumOSVersion"],
            }],
            "appPermissions": {
                "entitlements": [],
                "privacy": {k: v for b in bilgi for k, v in b.items() if k.endswith("UsageDescription")},
            },
        }],
        "news": [],
    }


if __name__ == "__main__":
    print(json.dumps(kaynak(*sys.argv[1:4]), indent=2))
