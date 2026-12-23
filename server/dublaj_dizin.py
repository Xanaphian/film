"""Resmî Türkçe YouTube kanalları ve kanallardaki yapımların kimlikleri (dublaj.py kullanır).

Kanallar yapımları Türkçe adlarıyla yayınlar ("Sürekli Dizi", "Ağır Yaşamlar"); katalog ise
özgün adla çalışır. YAPIMLAR ikisini bağlar, aramada Türkçe adla bulunmalarını da sağlar.
Yeni kanal eklemek için KANALLAR'a, adı tutmayan yapım için _TABLO'ya satır yeter.
"""

from __future__ import annotations

from typing import NamedTuple


class Kanal(NamedTuple):
    ad: str
    asil: str = ""            # kanal tek yapımınsa kimliği: başlıkta ad geçmese de onundur
    isaret: bool = False      # dublajlı olmayan videolar da var: başlıkta "Türkçe dublaj" aranır
    kesit: bool = False       # kısa sahneleri ayrı video yapar: "tam bölüm"/numara aranır
    film: bool = False        # yalnız filmleri alınır
    surum: bool = False       # sahneleri, kısa ve uzun kesimleri de ayrı ayrı yayınlar: bkz. dublaj._surumler
    cok_dilli: bool = False   # dünya kanalı: videoları çok sesli, Türkçesi de var (youtube.py Türkçe sesi seçer)
    haric: str = ""           # başlığında bu geçenler alınmaz (Türkçe olduğu doğrulanamayan videolar)


# Yalnız yapımcı, yayıncı ve dağıtımcıların kendi kanalları (yeni kanal bulmanın en iyi yolu
# bunların YouTube sayfasında öne çıkardığı kanallara bakmak). Hak sahibi olduğu
# anlaşılamayan kanallar (Tiwi, MovieBox, Movie Time, Atlantik Medya, Aqua Film…) bilerek yok.
KANALLAR: dict[str, Kanal] = {
    # Türkçede adı "GLITCH TÜRKÇE", başlıkları da Türkçe gelir
    "UCn_FAXem2-e3HQvmK-mOH4g": Kanal("GLITCH Türkçe", cok_dilli=True),
    # çizgi film kanalları
    "UCehmwSZGPod7JFbHJspmxzQ": Kanal("Cartoon Network Türkiye", kesit=True),
    "UCai9a-7GjCkWiaV7cCkIMJg": Kanal("Cartoonito Türkiye", kesit=True),
    "UCiTtqNjfg2jLH2uraXbnwow": Kanal("Disney Kids Türkiye", kesit=True),
    "UCqHtl9mLowWQ479gcxweLZg": Kanal("Spacetoon Türkiye"),
    "UCXubWkywqYY41EplUGEUwQg": Kanal("WildBrain Çocuklar"),
    "UCVbCXWXWd0WCNhdBnmP_TmA": Kanal("Minika"),
    "UC9X88P0O8YaX1nWwIFPoamw": Kanal("MinikaGO"),
    "UCNk_tdNLHW_8JgWDdUa7mTQ": Kanal("MinikaÇOCUK"),
    # yapımların kendi kanalları
    "UCEjjDxRBjrbZ65gABYBfROQ": Kanal("Gumball Türkçe", "tt1942683"),
    "UCwXYPDSqsv61XlpfCpcwWRA": Kanal("Mucize - Uğur Böceği ile Kara Kedi", "tt2580046", kesit=True),
    "UCWbaNJJJQWBOX9U9H9K52Ag": Kanal("Maşa ile Koca Ayı", "tt1884856"),
    "UCOTtx7aofPmgcwMp8cLQKHw": Kanal("Şirinler Türkçe", "tt0081933"),
    "UCRNLjEyCK0xwC8DM6TqJqGA": Kanal("Winx Club Türkiye", "tt0421482"),
    "UC9L62qJ7c4HXrqWC-eeWQww": Kanal("Barbie Türkiye"),
    "UC0M8NhDag8NahumrVNhIuag": Kanal("PAW Patrol Türkiye", "tt3121722"),
    "UCIA3D9AIv1U3HovkShdnoyg": Kanal("Transformers Türkçe"),
    "UCG3xAc49khedMKudeWwWxqg": Kanal("Peppa Pig Türkçe", "tt0426769"),
    "UCyqeF-0XyfeEHmz6QO2PUUA": Kanal("My Little Pony Türkçe", "tt1751105"),
    "UC3ly5ABqAfilKmzj8Fc8t8w": Kanal("Konuşan Tom Türkçe"),
    "UCP67RkDKH3Nq9RGjCeyKEeA": Kanal("Bob Usta", "tt13499396"),
    "UCaCCcp8QjivGh9M2w1C7l7Q": Kanal("İtfaiyeci Sam", "tt0329829"),
    "UCTSqeyl0_d8ZbpchNkEGN2Q": Kanal("Pocoyo Türkçe", "tt0487849"),
    "UCpdA8_Y7iKQEccAOwAXxJUw": Kanal("Caillou Türkçe", "tt0262153"),
    "UCEWV7PCuyfXobZWIN1r0yhQ": Kanal("Twirlywoos Türkçe", "tt4481920"),
    "UCTz6C3o-nnLu5ZDyXPiilbA": Kanal("Teletubbies Türkçe", "tt0142055"),
    "UCpj7_59c8EFPJolL2uAUhcg": Kanal("Topsy ve Tim", "tt3364206"),
    "UC5l6byk6U87v9SsHslcTsbw": Kanal("Oddbods Türkçe", "tt6229656"),
    "UCKS1HX4moHCcDBZnM9k4giw": Kanal("Booba Türkçe", "tt6581428"),
    "UCQ-aQK4lA3N1qQrwDWRC9qw": Kanal("Robocar Poli Türkçe", "tt4763642"),
    "UCA5kP-MwRXm0kQ1m9n230lQ": Kanal("Bluey Türkçe", "tt7678620"),
    "UC-27-zuSttD6y5ODB7RJRdQ": Kanal("Pijamaskeliler", "tt4148744"),
    "UCLDUF5JqXn2FAXY3tAAl6TQ": Kanal("Monster High Türkçe", "tt14118188"),
    "UCH4OuJqlsi-O0aqGs75YM_Q": Kanal("Ever After High Türkçe", "tt3312378"),
    "UCjOERgaixgjOni9PNGJK_fA": Kanal("Kuzular Firarda", "tt0983983"),
    "UCfMzT4GRIQXP2nVG2QsYYSQ": Kanal("Studio100 KIDS Türkiye"),
    "UCP_Aon3Yu6YyCxEj1IJLvGw": Kanal("Blippi Türkçe", "tt10223226"),
    "UCVMYYDz3ObHUR3JTbWUnfBQ": Kanal("Çilek Kız - WildBrain", "tt1815377"),
    "UC8SWhVf8oqmjfsqHMuGyDLg": Kanal("WildBrain Onur Listesi"),
    "UCeMWN775ooVolMgNyf3sW3w": Kanal("44 Kedi", "tt9699148"),
    "UCCAoxRojSjVeduZ2DACGVUA": Kanal("Ricky Zoom Türkçe", "tt10932166"),
    "UC16edy3furljwD9--NLhllg": Kanal("Gormiti Türkçe", "tt9077350"),
    "UC3P-D6deOSEypR1uaW3fdWg": Kanal("Transformers Çocuklar"),
    "UCi6Ixa2yl1YBzTrjG1SKFBQ": Kanal("Ben 10 Türkçe", kesit=True),
    "UC4GzPPNfIM9YWIJgMYv2JYw": Kanal("True ve Gökkuşağı Krallığı", "tt5607658"),
    "UCR2UhNWL1JxIXCa_hpVchsA": Kanal("Harika Kanatlar", "tt3600266"),
    "UCci_1TYZq75xVPNic-zgFBg": Kanal("Küçük Otobüs Tayo", "tt3270208"),
    "UC27S9od76EUQNvKjhNv8N9Q": Kanal("Süper Golcüler Türkçe", "tt1945937"),
    "UCb2hduhWqkr4781Z7yx1ZZA": Kanal("Cry Babies Türkçe", "tt11067738"),
    "UCJJ1clwv4q-MWJpre7Psu_g": Kanal("Enchantimals Türkiye", "tt9304186"),
    "UCqkgcv13g7YeeHT7Eagz6tQ": Kanal("Treehouse Direct Türkçe"),
    "UC6SCapg0Dl0hxOEh8B7UWBw": Kanal("Gecko'nun Garajı", "tt14865674"),
    "UCX_2BVsEs7U3mZ3M9_5pa1Q": Kanal("Lucky Luke Resmî Türk", "tt0175863", haric="LUCKY LUKE TÜRK - "),
    "UCGJdlAwIrzaS2DYie-WcHBg": Kanal("Mia and me Türkiye", "tt2203143"),
    "UCYVsAhaJuX9d5sCxE-LLslg": Kanal("Gökkuşağı Ruby - WildBrain", "tt5828144"),
    "UCK-rEHhYpS5eMzH9JtI-rOQ": Kanal("Baby Alive Türkçe", "tt23470004"),
    "UCh4ES3RQFQO15LDLXg8mfuA": Kanal("WildBrain Eğlence Parkı"),
    "UCO2OSYPcGsJhbc9ZjOVRL_w": Kanal("WildBrain Gadget Garajı"),
    "UC9E-aL5g4hq2HQw0GFfggxQ": Kanal("WildBrain Aksiyon Arenası"),
    "UC3Fii9XR4al_jyYjoa3ZSqw": Kanal("WildBrain Kurtarma İstasyonu"),
    "UC1fptvVI0T7PywN1YYGTIPg": Kanal("WildBrain Aile Eğlence Evi"),
    "UCuxauf8ex-QeOjSuWCaMrLA": Kanal("FilmMedya Çocuk", isaret=True, film=True),
    "UC5oAsF12oZ9L9xCV4EvwnOA": Kanal("Cave Club Türkiye", "tt12693830"),
    "UCZLh2PUlnzG1k9LqZAG-QJg": Kanal("Rainbow High Türkiye", "tt13488080"),
    "UC1ly-IKDTz9PQl31F4JtV7w": Kanal("L.O.L. Surprise! Türkiye", "tt15332984"),
    "UCovav2A4vB5HWORzgB7YC_Q": Kanal("Küçük Kamyon Leo", "tt8475950"),
    "UCW-DgjGFPTJmj8rqCsNGgVA": Kanal("Morphle Türkçe", "tt10087694"),
    "UClzojNX_9GuNDjf_8qZ9y0w": Kanal("Go Buster Türkçe", "tt10087604"),
    "UC_HzofEL7aSKvspJKHgUchQ": Kanal("Thomas ve Arkadaşları Türkiye", "tt0086815"),
    "UCUw5UgenZkSk82IVNEQCKyA": Kanal("Johnny Test Türkçe", "tt0454349"),
    "UCLlrdwqnaRGCUyPuOPa3jtg": Kanal("Küçük Tren Titipo", "tt12987396"),
    "UCLqQc7ZGWTO3Z9g3t-xNIzg": Kanal("ALVINNN!!! ve Sincaplar", "tt3496230"),
    "UCDelGnRykb2fCejdPlN_D_A": Kanal("Pororo Küçük Penguen", "tt3968668"),
    "UCgYnpskp4xCde1wxQUh5Z9g": Kanal("Polly Pocket Türkiye", "tt8673042"),
    "UC-nRp970pH2mwSK0HoZUUJw": Kanal("Code Lyoko Resmî Türk", "tt0417311"),
    "UCXWjlOmA39R_mJ27SOGHF4w": Kanal("Funky Cops Resmî Türk", "tt0367324"),
    "UCzvRtrE6ISAIqLDKWgRwyMA": Kanal("Vikingler Viki Türkçe", "tt0278855"),
    "UChEz3rvtdlwB572gnQ5FQzw": Kanal("Arı Maya", "tt2724814"),
    "UCwWGxzqBjVgAPxGa8w7INmQ": Kanal("Daniel Tiger Türkçe", "tt2014553"),
    "UCb7pmGUJGYa3ox3i2yg4hBQ": Kanal("Robot ARPO Türkçe", "tt15816306"),
    "UC-ym3QVC-K2dnK5np31WfeQ": Kanal("Sevimli Ufaklıklar", "tt4196322"),
    "UChQmItYgwNdZ_bmj5Kl8Mlg": Kanal("AnimaCars Türkçe"),
    # belgesel, yaşam ve dizi
    "UCuEgo07zsZr_FTcNTETRS5Q": Kanal("DMAX Türkiye"),
    "UCFRlf6tcfcWl1R1yQvR1IrA": Kanal("TLC Türkiye"),
    "UC5AeaBZIUZQpVeGMobcPI2Q": Kanal("TLC Suç ve Araştırma"),
    "UCHCeOzFkbW8mu-vW-3B-kBw": Kanal("TLC Emlak ve Dekorasyon"),
    "UCLlZz_vzpgovxvR4PJWMLAQ": Kanal("TLC Sıra Dışı Hayatlar"),
    "UCgcQC9rA-P0dtSxU3YOkyJA": Kanal("Evliliğe 90 Gün (TLC)"),
    "UC5oHnvdjJVuPDsPTOksH1Sg": Kanal("Altın Peşinde (Discovery)"),
    "UCxeNY_SY0risFfZ0igm9DGg": Kanal("Kanal 7 Pakistan Dizileri"),
    "UCGjIhnHpPFg9Vc8FHGpTqTQ": Kanal("Kanal 7 Tayland Dizileri"),
    # Kanal 7'nin Türkçe dublajlı dizilerinin kendi kanalları
    "UC7ub75-HLeS3_FqGvWsiOOw": Kanal("Masum", surum=True),
    "UCdJdoxbSE8gKBXMq6o52o5g": Kanal("Deli Divane", surum=True),
    "UCT35RmOdeBdEDJ9V3mlkkng": Kanal("Can Yoldaşım", surum=True),
    "UCWIdaGTvSwA_tfbVC9UsWSQ": Kanal("Güz Masalı", surum=True),
    "UC5B4R39A21-hVQ1ReTpQf9Q": Kanal("Tatlı Bela", surum=True),
    "UCB4KBG0m73KJdl7ZNjeeoRw": Kanal("Kaderimsin", surum=True),
    "UCRlRRyO1rMA1p23UQ5ei6eQ": Kanal("Candan Öte", surum=True),
    "UCK3s6Dc9ESJ0mi56oMi--wQ": Kanal("Alaaddin", surum=True),
    "UC_4axu5x5qKjnrfllYcdy1g": Kanal("Düşman Başına", surum=True),
    "UC0sg-sFm9IekoOEeyU4Ftgg": Kanal("Her Halimle Sev", surum=True),
    "UCpqiUdxWXEGHPb10UiT-8Dg": Kanal("Zor Sevda", surum=True),
    "UC_hnVXTZDQL7VZpX1a18QPA": Kanal("Kördüğüm", surum=True),
    "UCz2IAwVSZI-VHYsRWd8M0DA": Kanal("Benimle Kal", surum=True),
    "UC_gj6MgB1H0B1unPvYdSpVw": Kanal("Seni Severken", surum=True),
    "UCSsPXDYfILwuxDQSi9X-ktQ": Kanal("Bahar Yeli", surum=True),
    "UCSgbGwrP4AsB8zVjZM3uJig": Kanal("Sana Her Baktığımda", surum=True),
    "UCMWuwKmP20OGJlQ1gM9RkRg": Kanal("Bilmezler ki Kalbimdesin", surum=True),
    "UCPl9j50XyWY08PYMR82KwAA": Kanal("Saklı Bahar", surum=True),
    "UCte_o7NybxrWJV0KRJheWkw": Kanal("Benim Masalım", surum=True),
    "UCmdO7R7Oip6fjOfgA_Q_XPA": Kanal("Savaşçı", surum=True),
    "UCxqbATz_0RDoLoGkaodvcKg": Kanal("Sensiz Olmaz", surum=True),
    "UC4gR6nae0VicGIv3NCdWlTQ": Kanal("Sev Yeter", surum=True),
    "UCQxD8BepcRwR3PeSwEXsIKQ": Kanal("Aşk Bir Rüya", surum=True),
    "UCgBVeyktOVUmHvex5yZsaww": Kanal("Yaralı Kalbim", surum=True),
    "UCnep_bR-cOYMOTywUbY5xyQ": Kanal("Benimsin", surum=True),
    "UCDC9JvYOT1hDOjpRcbbeqpg": Kanal("Yalancı Bahar", surum=True),
    "UCdF89sU_pT9PmTk9XlQGhKg": Kanal("İki Yabancı", surum=True),
    "UChJS7X_sAjm9EXiLdkS3iHA": Kanal("Ah Kalbim", surum=True),
    "UCU2_uN1YQ2suiGjFiCyfYjQ": Kanal("Gir Dünyama", surum=True),
    "UCytQnPviXh3NvvaCsi7rJyw": Kanal("Bıçak Sırtı", surum=True),
    "UCVXloUnJRkIE7jJMOikquxQ": Kanal("İkimizin Yerine", surum=True),
    "UCcptWIvVeqZOxTZLZ57X02g": Kanal("Kara Sevdam", surum=True),
    "UCLjXU3Iqx16-9uj6Kw-qc2A": Kanal("Gönül Sözüm", surum=True),
    "UCi0ayiA5ilxY9zc8Vjr6qNg": Kanal("Kafes", surum=True),
    "UC17KHtpDZw4O8qftr4QOcLA": Kanal("Yazgının Ötesinde", surum=True),
    "UCkhcJ6Pzzhxf-UNpGy_RYmw": Kanal("Kalbim Sana Emanet", surum=True),
    "UCp7V7TufN6g76jJtOoZ1LTA": Kanal("Aşk Ağlatır", surum=True),
    "UCEUeAtK-VWah2zmoZmgwjCg": Kanal("Adına Aşk Diyorlar", surum=True),
    "UCzpcaCa-_9kwpk992S3Oi6w": Kanal("İntikam Ateşi", surum=True),
    "UCv4kItv2u5Uzq0RDBH9Xl2w": Kanal("Aşk Çıkmazı", surum=True),
    "UCOpKuda5Ld_oc0Gdr31knmA": Kanal("Hz. Yusuf", surum=True),
    "UCtTniVLELBEXegKqPzyKJaA": Kanal("Kanal 7 Hint Dizileri", surum=True),
    "UCUZ-3tW6yl6uTxgLhuFLgsQ": Kanal("Kanal 7 Dizileri", surum=True),
    "UCOPmvT9r3BpCFriw8ih7mwQ": Kanal("Chandrakanta", surum=True),
    "UCyJul-jwCdC5FDwhm2GSlRA": Kanal("Hayalet Sevgilim", surum=True),
    "UCA1phEjgQA9AJ5SeLAHpiTg": Kanal("Deli Kalp", surum=True),
    "UCk6T_Nlw_p8A-QDdCrVvEqg": Kanal("Tutku", surum=True),
    "UCLGnG9rwbhyLSInlBklIzuQ": Kanal("Bambaşka Biri", surum=True),
    "UC8NrcOmoSOL8e9amK3d-L0g": Kanal("Pinky'nin Aşk Hikâyesi", surum=True),
    "UCGmjay-v6TfrnKZ8Nv2v5FQ": Kanal("Tesadüfen Aşk", surum=True),
    "UCgTcWtOn006b1br76DDbOKg": Kanal("Aşkın Cazibesi", surum=True),
    "UCS16oW9lkVwdgJlU1c9MMcA": Kanal("En İyi Hint Dizileri", surum=True),
    "UCi275wheNKiJeqx5f2vNrqw": Kanal("Efsane Hint Dizileri", surum=True),
    "UCKQn6WoTpXi0CrPbxJkBT8w": Kanal("Sözüm Var Sevdaya", surum=True),
    "UCuYoz2TqbombBQ2AZr_pHgA": Kanal("Seninle Yeniden", surum=True),
    "UCCBHk7eyDPWT4nkPHxTuQIw": Kanal("Aşka Tutsak", surum=True),
    "UC6seFp_7XJqy6zcgSHBpkKQ": Kanal("Aşk Yakar", surum=True),
    "UCR0yFbf9w4K6Nk6kTcokXqQ": Kanal("İki Kız Kardeş", surum=True),
    "UCrpTETMsDeEeRv4Wpe95row": Kanal("Bir Gönül Hikâyesi", surum=True),
    "UCws6xOad0Pqd-pTeDez5x-Q": Kanal("Unutmayacağım", surum=True),
    "UCu9Ok04w2h0C7Dxwfag8big": Kanal("Hayat Arkadaşım", surum=True),
    "UCyLXfCOoBx8pfkQn0Twgwcg": Kanal("Kız Kardeşler", surum=True),
    # film dağıtımcıları
    "UCYCHeTWq8auCOnmnhnQLq-w": Kanal("Bir Film", isaret=True, film=True),
    "UCCrixbm-VmNrQkJ5bkieKsA": Kanal("Sinemood", isaret=True, film=True),
    "UC99bDGwzHLHr5P7zWHAygOQ": Kanal("Sinemood Kids", isaret=True, film=True),
    "UCiaKjJZY8JXNyUKNavXtrLA": Kanal("Weco Film", isaret=True, film=True),
    "UCPevkZnu1wCLM2y5Kzm10EQ": Kanal("Film Şimdi (Weco)", isaret=True, film=True),
    "UCqCi1kwhwRTNd7BWftzGRIw": Kanal("Weco Yabancı Filmler", isaret=True, film=True),
    "UCyU79VQwRCIeFWZTgktWu6Q": Kanal("Aksiyon Filmleri (Weco)", isaret=True, film=True),
    "UCN2-7MQHxM-l0mgi00xsr1Q": Kanal("Özen Film", isaret=True, film=True),
    "UC_RVNHbrV5nsl3of6a4F9Uw": Kanal("Fabula Films", isaret=True, film=True),
    "UCZcrFBRznrUBGhfZdZ04-Gw": Kanal("FilmMedya", isaret=True, film=True),
}


class Yapim(NamedTuple):
    kimlik: str               # IMDb
    ad: str                   # gösterilen Türkçe ad
    ozgun: str
    yil: int
    adlar: tuple[str, ...]    # kanaldaki başlıklarda geçen adlar (sade)
    en_az: int                # tek bölümün süresi, dk
    en_cok: int
    film: bool = False


# kimlik | Türkçe ad | özgün ad | yıl | başlıktaki adlar | bölüm süresi (dk)
# Üsttekiler ana sayfada önce gösterilir. Aynı adlı iki yapımı bölüm süresi ayırır.
_TABLO = """
tt2580046 | Mucize: Uğur Böceği ile Kara Kedi | Miraculous: Tales of Ladybug & Cat Noir | 2015 | mucize; miraculous; mucize ugur bocegi; mucize ugur bocegi ile kara kedi; miraculous ladybug | 18-35
tt1942683 | Gumball | The Amazing World of Gumball | 2011 | gumball; gumball in muhtesem dunyasi | 9-16
tt1884856 | Maşa ile Koca Ayı | Masha and the Bear | 2007 | masa ile koca ayi; masa ve koca ayi; masa ve ayi; masha and the bear | 5-12
tt0081933 | Şirinler | The Smurfs | 1981 | sirinler; smurfs | 9-31
tt0421482 | Winx Club | Winx Club | 2004 | winx club; winx | 18-30
tt0760437 | Ben 10 | Ben 10 | 2005 | ben 10; ben 10 klasik | 18-30
tt27610198 | İnanılmaz Dijital Sirk | The Amazing Digital Circus | 2023 | inanilmaz dijital sirk; the amazing digital circus | 15-65
tt15599734 | Murder Drones | Murder Drones | 2021 | murder drones | 8-35
tt1710308 | Sürekli Dizi | Regular Show | 2010 | surekli dizi; regular show | 9-25
tt1305826 | Macera Zamanı | Adventure Time | 2010 | macera zamani; adventure time; adventure time with finn and jake | 9-25
tt0280277 | Mr. Bean (çizgi dizi) | Mr. Bean: The Animated Series | 2002 | mr bean; bay bean; bay fasulye | 18-35
tt2152112 | Ağır Yaşamlar | My 600-lb Life | 2012 | agir yasamlar | 35-130
tt0446809 | Ölümcül Av | Deadliest Catch | 2005 | olumcul av | 35-100
tt24854896 | Öylesine Derin | Tere Bin | 2022 | oylesine derin; tere bin | 55-130
tt1549918 | Tamirat Tadilat | Wheeler Dealers | 2003 | tamirat tadilat | 18-60
tt1674417 | İkinci El Kralları | Hardcore Pawn | 2009 | ikinci el krallari | 15-60
tt5489746 | Kötülük Yanıbaşımda | Evil Lives Here | 2016 | kotuluk yanibasimda | 35-60
tt0426769 | Peppa Pig | Peppa Pig | 2004 | peppa pig; peppa; peppa domuz | 4-16
tt3121722 | PAW Patrol | PAW Patrol | 2013 | paw patrol; pati devriyesi | 9-25
tt7678620 | Bluey | Bluey | 2018 | bluey | 5-12
tt0262153 | Kayu | Caillou | 1997 | caillou; kayu; caillou turkish | 9-35
tt27865962 | Beyblade X | Beyblade X | 2023 | beyblade x | 18-30
tt1659175 | Transformers: Prime | Transformers: Prime | 2010 | transformers prime | 18-30
tt21982558 | Nefes (Siyani) | Siyani | 2022 | nefes siyani; siyani | 55-130
tt7639726 | Kral Şakir | King Shakir | 2016 | kral sakir | 9-30
tt4148744 | Pijamaskeliler | PJ Masks | 2015 | pijamaskeliler; pj masks | 9-30
tt2771780 | Teen Titans Go! | Teen Titans Go! | 2013 | teen titans go | 9-25
tt4839610 | Kafadar Ayılar | We Bare Bears | 2015 | kafadar ayilar; we bare bears | 9-25
tt6148376 | Ben 10 (2016) | Ben 10 | 2016 | ben 10 | 9-15
tt1192169 | Ben 10: Uzaylı Gücü | Ben 10: Alien Force | 2008 | ben 10 uzayli gucu; uzayli gucu; ben 10 alien force | 18-30
tt1622696 | Ben 10: Ultimate Alien | Ben 10: Ultimate Alien | 2010 | ultimate alien; ben 10 ultimate alien | 18-30
tt13303478 | Kafadar Ayıcıklar | We Baby Bears | 2022 | kafadar ayiciklar | 9-25
tt0175058 | Powerpuff Girls | The Powerpuff Girls | 1998 | powerpuff girls; powerpuff | 9-25
tt37522729 | Tom ve Jerry | Tom and Jerry | 1940 | tom ve jerry; tom jerry; tom and jerry | 5-25
tt3559124 | Tom ve Jerry Şov | The Tom and Jerry Show | 2014 | tom ve jerry sov; tom ve jerry show; tom and jerry show | 5-25
tt14833766 | Tom ve Jerry New York'ta | Tom and Jerry in New York | 2021 | tom ve jerry new york ta | 5-25
tt0220880 | Korkak Köpek | Courage the Cowardly Dog | 1999 | cesur korkak kopek; korkak kopek | 7-25
tt0278238 | Samuray Jack | Samurai Jack | 2001 | samuray jack; samurai jack | 18-30
tt0115157 | Dexter'ın Laboratuvarı | Dexter's Laboratory | 1996 | dexter in laboratuvari | 7-30
tt0118360 | Johnny Bravo | Johnny Bravo | 1997 | johnny bravo | 7-30
tt0184111 | Ed, Edd ve Eddy | Ed, Edd n Eddy | 1999 | ed edd eddy; ed edd ve eddy; ed edd n eddy | 9-30
tt0312109 | Kod Adı: Afacanlar | Codename: Kids Next Door | 2002 | kod adi afacanlar | 9-30
tt0419326 | Foster'ın Hayali Dostlar Mekânı | Foster's Home for Imaginary Friends | 2004 | foster in hayali dostlar mekani | 18-30
tt1178180 | Kulak Jack | The Marvelous Misadventures of Flapjack | 2008 | kulak jack; flapjack; kulak jack in muhtesem maceralari | 9-30
tt7713450 | Craig'in Krallığı | Craig of the Creek | 2018 | craig in kralligi | 9-25
tt8019790 | Elma ve Soğan | Apple & Onion | 2018 | elma ve sogan | 9-25
tt3061050 | Clarence | Clarence | 2014 | clarence | 9-25
tt3042608 | Uncle Grandpa | Uncle Grandpa | 2013 | uncle grandpa | 9-25
tt0361201 | Megas XLR | Megas XLR | 2004 | megas xlr | 18-30
tt0419315 | Kamp Lazlo | Camp Lazlo | 2005 | kamp lazlo | 9-30
tt0419348 | Juniper Lee | The Life and Times of Juniper Lee | 2005 | juniper lee | 18-30
tt0451461 | Arkadaşım Maymun | My Gym Partner's a Monkey | 2005 | arkadasim maymun | 9-30
tt0283226 | Casus Kızlar | Totally Spies! | 2001 | casus kizlar; totally spies | 9-30
tt8146760 | Yaz Kampı Adası | Summer Camp Island | 2018 | yaz kampi adasi | 9-25
tt32604054 | Sürekli Dizi: Kayıp Kasetler | Regular Show: The Lost Tapes | 2026 | surekli dizi kayip kasetler; kayip kasetler | 9-25
tt36985473 | Gumball'un Muhteşem Tuhaf Dünyası | The Wonderfully Weird World of Gumball | 2025 | gumball in muhtesem tuhaf dunyasi; muhtesem tuhaf dunyasi; gumball un muhtesem tuhaf dunyasi | 9-16
tt8543208 | Sevimli Kahramanlar Hikâyeler | Looney Tunes Cartoons | 2020 | sevimli kahramanlar hikayeler; looney tunes cartoons | 5-25
tt13362852 | Minik Kahramanlar Üniversitesi | Tiny Toons Looniversity | 2023 | minik kahramanlar universitesi | 9-30
tt8649544 | Cesur Prens Ivandoe | The Heroic Quest of the Valiant Prince Ivandoe | 2023 | cesur prens ivandoe; prens ivandoe | 9-25
tt15614260 | Keçi Kız | Goat Girl | 2023 | keci kiz | 9-25
tt33344070 | SuperThings | SuperThings | 2024 | superthings | 5-25
tt39059936 | Kucho | Kucho | 2026 | kucho | 5-25
tt29078926 | Lana Uzunsakal | Lana Longbeard | 2024 | lana uzunsakal | 9-25
tt5607658 | True ve Gökkuşağı Krallığı | True and the Rainbow Kingdom | 2017 | true ve gokkusagi kralligi | 18-30
tt14396930 | Jade Armor | Jade Armor | 2022 | jade armor | 18-30
tt27502465 | Ninjago: Ejderhaların Yükselişi | Ninjago: Dragons Rising | 2023 | ejderhalarin yukselisi; ninjago ejderhalarin yukselisi | 18-30
tt1871731 | Ninjago | Ninjago | 2011 | ninjago; lego ninjago | 18-30
tt11917738 | Lamput | Lamput | 2016 | lamput | 5-25
tt24165980 | Hero Inside | Hero Inside | 2023 | hero inside | 9-25
tt13292830 | Batwheels | Batwheels | 2022 | batwheels | 9-25
tt15537894 | Moley | Moley | 2021 | moley | 9-25
tt4215734 | Sakin Ol Scooby-Doo! | Be Cool, Scooby-Doo! | 2015 | sakin ol scooby doo | 18-30
tt21050232 | Bugs Bunny Yapı Ustaları | Bugs Bunny Builders | 2022 | bugs bunny yapi ustalari | 9-25
tt14075028 | Jessica'nın Büyük ve Küçük Dünyası | Jessica's Big Little World | 2023 | jessica nin buyuk ve kucuk dunyasi; jessica nin buyuk kucuk dunyasi | 9-25
tt22095884 | Nana Zanana | Nana Zanana | 2022 | nana zanana | 5-25
tt6717058 | Grizzy ve Lemmingler | Grizzy & the Lemmings | 2016 | grizzy ve lemmingler | 6-25
tt43440828 | Bebek Lemmingler | Baby Lemmings | 2026 | bebek lemmingler | 5-25
tt35718146 | Karters | Karters | 2025 | karters | 9-25
tt26708692 | Barney'nin Dünyası | Barney's World | 2024 | barney nin dunyasi | 9-25
tt14734616 | Mush-Mush | Mush-Mush and the Mushables | 2020 | mush mush; mush mush ve arkadaslari | 9-25
tt27302116 | Lu ve Yuva Arkadaşları | Lu & the Bally Bunch | 2023 | lu ve yuva arkadaslari | 5-25
tt33144258 | Toad ve Arkadaşları | Toad & Friends | 2024 | toad ve arkadaslari | 9-25
tt8975856 | Sevimli Ayıcıklar | Care Bears: Unlock the Magic | 2019 | sevimli ayiciklar | 9-25
tt26699362 | Yıldızlararası Ella | Interstellar Ella | 2022 | yildizlararasi ella | 9-25
tt2136138 | Prenses Sofia | Sofia the First | 2012 | prenses sofia | 18-30
tt23731346 | Prenses Sofia: Kraliyet Sihri | Sofia the First: Royal Magic | 2026 | prenses sofia kraliyet sihri; kraliyet sihri | 9-30
tt6264782 | Mickey ve Çılgın Yarışçılar | Mickey and the Roadster Racers | 2017 | mickey ve cilgin yariscilar | 9-30
tt10862280 | Spidey ve Süper Arkadaşları | Spidey and His Amazing Friends | 2021 | marvel spidey ve inanilmaz arkadaslari; spidey ve super arkadaslari; spidey ve inanilmaz arkadaslari; spidey | 9-30
tt28689687 | Mickey'nin Kulüp Evi+ | Mickey Mouse Clubhouse+ | 2025 | mickey nin kulup evi; mickey farenin kulup evi; mickey fare nin kulup evi; mickey mouse kulup evi | 18-30
tt3008594 | Minnie'nin Fiyonk Dükkânı | Minnie's Bow-Toons | 2011 | minnie nin fiyonk dukkani | 4-25
tt1865718 | Esrarengiz Kasaba | Gravity Falls | 2012 | esrarengiz kasaba | 18-30
tt9308216 | Mucize: Chibi | Miraculous Chibi | 2018 | miraculous chibi; mucize chibi; chibi | 4-12
tt6979430 | Maşa'nın Korkunç Hikâyeleri | Masha's Spooky Stories | 2012 | masa nin korkunc hikayeleri | 4-12
tt14670820 | Şirinler (2021) | The Smurfs | 2021 | sirinler 3d; 3d sirinler; sirinler yeni dizi; yeni sirinler | 9-14
tt36582176 | Winx Club: Sihir Geri Dönüyor | Winx Club: The Magic Is Back | 2025 | sihir geri donuyor; winx club sihir geri donuyor | 18-30
tt7661472 | Barbie Rüya Evi Maceraları | Barbie Dreamhouse Adventures | 2018 | barbie ruya evi maceralari; barbie dreamhouse maceralari; barbie dreamhouse; barbie ruya evi | 4-30
tt23839344 | Barbie: Şehirde Hayat | Barbie Life in the City | 2022 | barbie sehirde hayat | 4-30
tt23858980 | Rubble ve Ekibi | Rubble & Crew | 2023 | rubble ve ekibi | 9-25
tt31519390 | Cocotama | Kamisama Minarai: Himitsu no Cocotama | 2015 | cocotama | 18-30
tt0168391 | Tom Sawyer'ın Maceraları | The Adventures of Tom Sawyer | 1980 | tom sawyer in maceralari; tom sawyer | 18-30
tt2548200 | Slugterra | Slugterra | 2012 | slugterra; ayaklarimizin altindaki dunya | 18-30
tt0305051 | Kiteretsu | Kiteretsu daihyakka | 1988 | kiteretsu | 18-30
tt4083422 | Doraemon | Doraemon | 2005 | doraemon | 9-30
tt37532884 | Kamen Rider Zeztz | Kamen Rider Zeztz | 2025 | kamen rider zeztz; kamen rider | 18-30
tt0220204 | Maruko | Chibi Maruko-chan | 1990 | maruko | 9-30
tt0409591 | Naruto | Naruto | 2002 | naruto | 18-30
tt17642570 | Tara Duncan | Tara Duncan | 2021 | tara duncan | 9-30
tt3604232 | Transformers: Gizlenen Robotlar | Transformers: Robots in Disguise | 2015 | robots in disguise; gizlenen robotlar; transformers robots in disguise | 18-30
tt9557812 | Transformers: Kurtarma Botları Akademisi | Transformers: Rescue Bots Academy | 2019 | transformers rescue bots academy; rescue bots academy | 9-25
tt2139371 | Transformers: Kurtarma Botları | Transformers: Rescue Bots | 2012 | rescue bots; kurtarma botlari; transformers rescue bots | 18-30
tt7264084 | Sunny Bunnies | Sunny Bunnies | 2015 | sunny bunnies | 9-35
tt4481920 | Twirlywoos | Twirlywoos | 2015 | twirlywoos; twirlywoo lar | 9-35
tt3364206 | Topsy ve Tim | Topsy and Tim | 2013 | topsy ve tim; topsy tim | 9-25
tt6966158 | Larva | Larva | 2011 | larva; larva karikatur; larva resmi | 9-35
tt3282216 | Orman Ritmi | Jungle Beat | 2003 | jungle beat; orman ritmi | 9-35
tt13066866 | Hidro ve Sıvı | Hydro and Fluid | 2012 | hydro and fluid; hydro fluid; hidro ve sivi | 9-35
tt1815377 | Çilek Kız | Strawberry Shortcake's Berry Bitty Adventures | 2009 | cilekli kurabiye; cilek kiz; strawberry shortcake | 18-35
tt4648640 | Konuşan Tom ve Arkadaşları | Talking Tom and Friends | 2014 | konusan tom ve arkadaslari; talking tom and friends | 9-15
tt12929402 | Konuşan Tom: Kahramanlar | Talking Tom Heroes | 2019 | konusan tom kahramanlar; talking tom kahramanlar; konusan tom heroes; talking tom heroes | 4-25
tt13011686 | Konuşan Tom Kısa Filmleri | Talking Tom Shorts | 2014 | konusan tom kisa filmler; konusan tom kisa filmleri; konusan tom kisalari; konusan tom; talking tom | 4-35
tt4049416 | LEGO Friends | LEGO Friends | 2012 | lego friends | 18-35
tt9327146 | LEGO Friends: Kızlar Görevde | LEGO Friends: Girls on a Mission | 2018 | lego friends girls on a mission; girls on a mission | 9-35
tt10332322 | LEGO City Maceraları | LEGO City Adventures | 2019 | lego city adventures; lego city maceralari; lego city | 9-35
tt27613744 | LEGO DREAMZzz | LEGO DREAMZzz | 2023 | lego dreamzzz; dreamzzz | 18-35
tt0454349 | Johnny Test | Johnny Test | 2005 | johnny test | 9-35
tt4791314 | Teletubbies (2015) | Teletubbies | 2015 | teletubbies; teletabiler | 9-16
tt0142055 | Teletubbies | Teletubbies | 1997 | teletubbies; teletabiler; teletubbiler | 17-35
tt15977598 | Spookiz | Spookiz | 2014 | spookiz | 9-35
tt4991910 | The Deep | The Deep | 2015 | the deep | 18-35
tt10987534 | Boy & Dragon | Boy & Dragon | 2019 | boy dragon; boy and dragon | 9-35
tt18270744 | My Little Pony: Masalını Anlat | My Little Pony: Tell Your Tale | 2022 | my little pony; masalini anlat; tell your tale; my little pony masalini anlat | 4-8
tt1751105 | My Little Pony: Arkadaşlık Sihirlidir | My Little Pony: Friendship Is Magic | 2010 | my little pony; arkadaslik sihirlidir; arkadaslik buyuludur; my little pony arkadaslik sihirlidir | 18-30
tt13499396 | Bob Usta | Bob the Builder | 2015 | bob usta; bob the builder | 9-16
tt0329829 | İtfaiyeci Sam | Fireman Sam | 1987 | itfaiyeci sam | 8-16
tt0487849 | Pocoyo | Pocoyo | 2005 | pocoyo | 5-16
tt6229656 | Oddbods | Oddbods | 2013 | oddbods | 5-16
tt27516539 | Minibods | Minibods | 2023 | minibods | 4-16
tt15202752 | Antiks | Antiks | 2017 | antiks | 4-16
tt6581428 | Booba | Booba | 2014 | booba | 4-16
tt4763642 | Robocar Poli | Robocar Poli | 2011 | robocar poli | 9-16
tt3600266 | Harika Kanatlar | Super Wings! | 2014 | super wings; harika kanatlar | 9-16
tt0983983 | Kuzular Firarda | Shaun the Sheep | 2007 | kuzular firarda; shaun the sheep; kuzu shaun; koyun shaun | 5-12
tt14118188 | Monster High | Monster High | 2022 | monster high; monster high turkiye | 9-30
tt3312378 | Ever After High | Ever After High | 2013 | ever after high | 4-30
tt1807859 | Kratt Kardeşler | Wild Kratts | 2010 | kratt kardesler | 18-30
tt30699064 | Dinoster | Dinoster | 2023 | dinoster | 9-25
tt28093013 | Petronix | Petronix Defenders | 2022 | petronix | 9-25
tt3232262 | Sonic Boom | Sonic Boom | 2014 | sonic boom | 9-25
tt7936336 | Tobot | Tobot | 2018 | tobot | 9-30
tt38349573 | Weasy Ailesi | The Weasy Family | 2025 | weasy ailesi | 5-25
tt2795864 | Peter Pan'ın Yeni Maceraları | The New Adventures of Peter Pan | 2012 | peter pan in yeni maceralari | 18-30
tt16444976 | Moka'nın Olağanüstü Maceraları | Moka's Fabulous Adventures! | 2020 | moka nin olaganustu maceralari | 6-25
tt11372936 | Berry Bees | Berry Bees | 2019 | berry bees; berry bees yeni nesil ajanlar | 9-25
tt11122274 | Team DroniX | Team DroniX | 2019 | team dronix | 9-25
tt7216288 | Robot Trenler | Robot Trains | 2015 | robot trenler | 9-25
tt11237990 | Turbozaurs | Turbozaurs | 2019 | turbozaurs | 5-25
tt2014553 | Kaplan Daniel'in Dünyası | Daniel Tiger's Neighborhood | 2012 | kaplan daniel in dunyasi; kaplan daniel | 9-30
tt16532808 | MeteoHeroes | MeteoHeroes | 2020 | meteoheroes | 9-25
tt31868196 | Dylan ile Oyun Zamanı | Dylan's Playtime Adventures | 2024 | dylan ile oyun zamani | 5-25
tt17060886 | Edmond ve Lucy | Edmond & Lucy | 2022 | edmond ve lucy; edmond lucy | 9-25
tt29489398 | Küçük Prens ve Arkadaşları | The Little Prince and Friends | 2023 | kucuk prens ve arkadaslari | 9-25
tt17374846 | Jonny Jetboy | Jonny Jetboy | 2021 | jonny jetboy | 9-25
tt32317692 | Grisu | Grisù | 2024 | grisu | 5-25
tt3140164 | Mofy | Mofy | 2013 | mofy | 4-25
tt6626994 | Tip ve Ailesi | Tip the Mouse | 2014 | tip ve ailesi | 5-25
tt37974915 | Paris ve Patili Dostları | Paris & Pups | 2025 | paris ve patili dostlari | 5-25
tt0451460 | Bay Becerikli | Handy Manny | 2006 | bay becerikli | 9-30
tt35660547 | Mini Kahramanlar Ormanda | Mini Heroes of the Forest | 2025 | mini kahramanlar ormanda | 5-25
tt38235853 | Maddie ve Triggs | Maddie + Triggs | 2023 | maddie triggs; maddie ve triggs | 5-25
tt7038964 | Tatlı Kedicikler | Kid-E-Cats | 2015 | tatli kedicikler | 4-25
tt12036274 | Maceracı Yüzgeçler | Finny the Shark | 2020 | maceraci yuzgecler | 5-25
tt2724814 | Arı Maya | Maya the Bee | 2012 | ari maya | 9-25
tt5828144 | Gökkuşağı Ruby | Rainbow Ruby | 2016 | gokkusagi ruby | 9-25
tt5687910 | Marsupilami | Marsupilami | 2000 | marsupilami | 18-30
tt10223226 | Blippi | Blippi | 2017 | blippi; blippi turkce | 5-35
tt0367367 | Max ve Ruby | Max & Ruby | 2002 | max ve ruby; max ruby | 18-30
tt1728224 | Pearlie | Pearlie | 2008 | pearlie | 18-30
tt0235918 | Sihirli Aileler (The Fairly OddParents) | The Fairly OddParents | 2001 | the fairly oddparents; fairly oddparents | 18-30
tt14865674 | Gecko'nun Garajı | Gecko's Garage - 3D | 2018 | gecko nun garaji; gecko | 4-25
tt0175863 | Red Kit (Lucky Luke) | Lucky Luke | 1983 | lucky luke; red kit; red kit lucky luke turk; sansli luke | 18-30
tt23470004 | Baby Alive | Baby Alive | 2019 | baby alive; baby alive turkce | 4-25
tt9699148 | 44 Kedi | 44 Cats | 2018 | 44 kedi; 44 cats | 10-15
tt9077350 | Gormiti | Gormiti | 2018 | gormiti | 9-15
tt3270208 | Küçük Otobüs Tayo | Tayo the Little Bus | 2010 | tayo; kucuk otobus tayo; tayo kucuk otobus; tayo turkce | 9-16
tt1945937 | Süper Golcüler (Supa Strikas) | Supa Strikas | 2008 | supa strikas; super golculer; supa strikas turkce; super golculer turkce | 18-28
tt11067738 | Cry Babies: Sihirli Gözyaşları | Cry Babies Magic Tears | 2018 | cry babies; cry babies magic tears; magic tears | 4-16
tt9304186 | Enchantimals | Enchantimals: Tales from Everwilde | 2018 | enchantimals; enchantimals turkiye | 4-16
tt12693830 | Cave Club | Cave Club | 2020 | cave club | 4-12
tt13488080 | Rainbow High | Rainbow High | 2020 | rainbow high; rainbow high turkiye | 5-14
tt15332984 | L.O.L. Surprise! Sürprizler Evi | L.O.L. Surprise! House of Surprises | 2021 | surprizler evi; l o l surprise; lol surprise | 5-14
tt8475950 | Küçük Kamyon Leo | Leo the Truck | 2014 | kucuk kamyon leo; leo kamyon | 4-12
tt10087694 | Morphle | Morphle | 2019 | morphle; morphle turkce | 4-35
tt10087604 | Go Buster | Go Buster! | 2018 | go buster; go buster turkce | 4-35
tt10932166 | Ricky Zoom | Ricky Zoom | 2019 | ricky zoom | 6-25
tt5509510 | Wissper | Wissper | 2015 | wissper | 5-25
tt1794595 | Orman Kitabı | The Jungle Book | 2010 | orman kitabi | 9-31
tt7956374 | Cleo ve Cuquin | Cleo & Cuquin | 2018 | cleo ve cuquin; cleo cuquin | 5-25
tt29248214 | Hazır mısın Eddie? | Ready Eddie Go! | 2023 | hazir misin eddie | 5-25
tt11876492 | Zoe ve Milo | Zoé et Milo | 2020 | zoe ve milo | 9-25
tt8447844 | Clifford | Clifford the Big Red Dog | 2019 | clifford | 9-30
tt11183572 | Xavier ve Gizli Müze | Xavier Riddle and the Secret Museum | 2019 | xavier ve gizli muze | 9-30
tt3062788 | Kate ve Mim-Mim | Kate & Mim-Mim | 2014 | kate ve mim mim | 9-25
tt1875337 | Geronimo Stilton | Geronimo Stilton | 2009 | geronimo stilton | 18-30
tt3469050 | Evliliğe 90 Gün | 90 Day Fiancé | 2014 | evlilige 90 gun | 35-130
tt6142940 | Evliliğe 90 Gün: Mutlu Son | 90 Day Fiancé: Happily Ever After? | 2016 | evlilige 90 gun mutlu son | 35-130
tt21034492 | Evliliğe 90 Gün: İngiltere | 90 Day Fiancé UK | 2022 | evlilige 90 gun ingiltere | 35-130
tt13990474 | Evliliğe 90 Gün: Bekâr Hayatı | 90 Day: The Single Life | 2021 | evlilige 90 gun bekar hayati | 35-130
tt9747398 | Ağır Yaşamlar: Şimdi Ne Yapıyorlar? | My 600-lb Life: Where Are They Now? | 2015 | agir yasamlar simdi ne yapiyorlar | 35-130
tt11617414 | Ağır Kardeşler | 1000-lb Sisters | 2020 | agir kardesler | 18-100
tt16967326 | Ağır Dostlar | 1000-lb Best Friends | 2022 | agir dostlar; agir dostlar jaz ve nesha | 35-100
tt6215600 | Kalabalık Aile | OutDaughtered | 2016 | kalabalik aile | 18-100
tt12872744 | Darcey ve Stacey | Darcey & Stacey | 2020 | darcey ve stacey | 35-100
tt2245937 | Çingene Düğünleri | My Big Fat American Gypsy Wedding | 2012 | cingene dugunleri | 35-100
tt2129304 | Bu Nasıl Otel | Hotel Impossible | 2012 | bu nasil otel | 35-60
tt1771742 | Bu Nasıl Restoran | Restaurant: Impossible | 2011 | bu nasil restoran | 35-60
tt2147632 | Restoran Dedektifi | Mystery Diners | 2011 | restoran dedektifi | 18-60
tt0983514 | Gordon Ramsay'nin Mutfak Kâbusları | Ramsay's Kitchen Nightmares | 2007 | gordon ramsay nin mutfak kabuslari; gordon ramsay ile mutfak kabuslari; mutfak kabuslari; kitchen nightmares | 35-60
tt2675448 | Temizlik Bağımlıları | Obsessive Compulsive Cleaners | 2013 | temizlik bagimlilari | 18-60
tt2152721 | Aşırı Pintiler | Extreme Cheapskates | 2011 | asiri pintiler | 18-60
tt34881067 | Tiklerimden Fazlasıyım | Baylen Out Loud | 2025 | tiklerimden fazlasiyim | 18-60
tt21102904 | El Moussa'lar ile Evini Yenile | The Flipping El Moussas | 2023 | el moussalar ile evini yenile | 18-60
tt2902088 | Rüya Gibi Evler (Tarek ve Christina) | Flip or Flop | 2013 | tarek ve christina; ruya gibi evler | 18-60
tt1239443 | Hamile Olduğumu Bilmiyordum | I Didn't Know I Was Pregnant | 2008 | hamile oldugumu bilmiyordum | 18-60
tt9625944 | Pastacıların Düellosu | Buddy vs. Duff | 2019 | pastacilarin duellosu | 35-60
tt6045142 | Doktor Çıbanım | Dr. Pimple Popper | 2018 | doktor cibanim; dr pimple popper | 18-60
tt32374361 | Harry Potter: Pastanenin Sihirbazları | Harry Potter: Wizards of Baking | 2024 | harry potter pastanenin sihirbazlari | 35-60
tt1933073 | Benim Belalı Kedim | My Cat from Hell | 2011 | benim belali kedim | 18-60
tt13091762 | 14 Çocuklu Derrico Ailesi | Doubling Down with the Derricos | 2020 | 14 cocuklu derrico ailesi; derrico ailesi | 18-60
tt1836419 | Kupon Çılgınlığı | Extreme Couponing | 2011 | kupon cilginligi | 18-60
tt1166709 | Gelinliğe Evet De | Say Yes to the Dress | 2007 | gelinlige evet de; gelinlige evet de amerika | 18-60
tt1809014 | Benim Tuhaf Alışkanlığım | My Strange Addiction | 2010 | benim tuhaf aliskanligim | 18-60
tt4388486 | Benim Muhteşem Tombul Hayatım | My Big Fat Fabulous Life | 2015 | benim muhtesem tombul hayatim | 18-60
tt3746948 | Johnston Ailesi | 7 Little Johnstons | 2013 | johnston ailesi; 7 kucuk johnston | 18-60
tt12564744 | Selena Gomez Mutfakta | Selena + Chef | 2020 | selena gomez mutfakta | 18-60
tt32544588 | Baldwin Ailesi | The Baldwins | 2025 | baldwin ailesi | 18-60
tt9056536 | Waldrop Ailesi | Sweet Home Sextuplets | 2018 | waldrop ailesi | 18-60
tt31193442 | Çocuk Programlarının Karanlık Yüzü | Quiet on Set: The Dark Side of Kids TV | 2024 | cocuk programlarinin karanlik yuzu | 35-60
tt13392648 | Anasının Kuzusu | I Love a Mama's Boy | 2020 | anasinin kuzusu | 18-60
tt32245188 | Tamirat Tadilat: Dünya Turu | Wheeler Dealers World Tour | 2024 | tamirat tadilat dunya turu | 35-60
tt2223298 | Hurda Avcıları | Salvage Hunters | 2011 | hurda avcilari | 35-60
tt5938484 | Kırsalda Yaşamak Zor | Homestead Rescue | 2016 | kirsalda yasamak zor | 35-60
tt6639066 | Altın Peşinde: Parker'ın Yolu | Gold Rush: Parker's Trail | 2017 | altin pesinde parker in yolu | 35-100
tt7749176 | Altın Peşinde: Köpüklü Sular | Gold Rush: White Water | 2018 | kopuklu sular; altin pesinde kopuklu sular | 30-100
tt9703198 | Dave Turin'in Kayıp Madeni | Gold Rush: Dave Turin's Lost Mine | 2019 | dave turin in kayip madeni | 35-100
tt14966112 | Altın Peşinde: Kış Serüveni | Gold Rush: Winter's Fortune | 2021 | kis seruveni; altin pesinde kis seruveni | 35-100
tt7252812 | 90 Gün Öncesi | 90 Day Fiancé: Before the 90 Days | 2017 | 90 gun oncesi; evlilige 90 gun 90 gun oncesi | 35-130
tt7826126 | Ağır Ailem | Family by the Ton | 2018 | agir ailem | 35-100
tt4263818 | İnanılmaz Bedenler | Body Bizarre | 2013 | inanilmaz bedenler | 35-60
tt12138676 | Cömert Ünlüler | Celebrity IOU | 2020 | comert unluler | 35-60
tt12169564 | 100 Günde Rüya Ev | 100 Day Dream Home | 2019 | 100 gunde ruya ev | 18-60
tt5710198 | Harabeden Harikaya | Good Bones | 2016 | harabeden harikaya | 35-60
tt10692686 | Tarek ile Evini Yenile | Flipping 101 | 2020 | tarek ile evini yenile | 18-60
tt8628426 | Rüya Gibi Evler Sahilde | Christina on the Coast | 2019 | ruya gibi evler sahilde | 18-60
tt10183798 | Mahallenin Ustaları | Rock the Block | 2019 | mahallenin ustalari | 35-100
tt3672590 | Kumsal Evi Avcıları | Beachfront Bargain Hunt | 2013 | kumsal evi avcilari | 18-60
tt5097258 | Ada Hayatı | Island Life | 2015 | ada hayati | 18-60
tt1800864 | Altın Peşinde | Gold Rush | 2010 | altin pesinde | 35-100
tt14141684 | Hoffman Altınları | Hoffman Family Gold | 2022 | hoffman altinlari | 35-60
tt4305162 | Bilinmeyene Yolculuk | Expedition Unknown | 2015 | bilinmeyene yolculuk | 35-100
tt11774420 | Sefer X | Expedition X | 2020 | sefer x | 35-60
tt1673441 | Çifte Kurtuluş | Dual Survival | 2010 | cifte kurtulus | 35-60
tt9558734 | Ed Stafford ile Kurtuluş Öyküleri | Ed Stafford: First Man Out | 2019 | ed stafford ile kurtulus oykuleri | 35-60
tt5141658 | Ed Stafford: Yaban Macerası | Ed Stafford: Into the Unknown | 2015 | ed stafford yaban macerasi | 35-60
tt4633666 | Ed Stafford ile Hayatta Kalmak | Marooned with Ed Stafford | 2013 | ed stafford ile hayatta kalmak | 35-60
tt8417266 | Gizli Milyarder | Undercover Billionaire | 2019 | gizli milyarder | 35-100
tt15213416 | Michelle Rodriguez ile Usta Şoförler | Getaway Driver | 2021 | michelle rodriguez ile usta soforler | 18-60
tt11122204 | Tamir Ustası Ant Anstead | Ant Anstead Master Mechanic | 2019 | tamir ustasi ant anstead | 18-60
tt7296380 | Escobar'ın Kayıp Milyonları | Finding Escobar's Millions | 2017 | escobar in kayip milyonlari | 35-60
tt8211564 | Opal Avcıları | Outback Opal Hunters | 2018 | opal avcilari; opal avcilari kizil kumlar | 35-60
tt0458259 | Kirli İşler | Dirty Jobs | 2005 | kirli isler | 14-60
tt10271544 | Richard Hammond ile Dev Yapılar | Richard Hammond's Big! | 2020 | richard hammond ile dev yapilar | 35-60
tt14906022 | Richard Hammond'ın Atölyesi | Richard Hammond's Workshop | 2021 | richard hammond in atolyesi | 35-60
tt23984846 | Antik Mühendislik | Ancient Engineering | 2021 | antik muhendislik | 35-60
tt11846606 | Coyote Peterson ile Vahşi Hayvanlar | Coyote Peterson: Brave the Wild | 2020 | coyote peterson ile vahsi hayvanlar | 18-60
tt4791250 | Doğada Dımdızlak XL | Naked and Afraid XL | 2015 | dogada dimdizlak xl | 35-100
tt3007640 | Doğada Dımdızlak | Naked and Afraid | 2013 | dogada dimdizlak | 35-100
tt1832668 | Evrenin İşleyişi | How the Universe Works | 2010 | evrenin isleyisi | 35-60
tt1312022 | Time Warp | Time Warp | 2008 | time warp | 18-60
tt3891038 | Bear Grylls ile Cehennemden Kaçış | Bear Grylls: Escape from Hell | 2013 | bear grylls ile cehennemden kacis | 35-60
tt4715246 | Son Alaskalılar | The Last Alaskans | 2015 | son alaskalilar | 35-60
tt3665674 | Alaska'yı Mesken Tuttuk | Alaskan Bush People | 2014 | alaska yi mesken tuttuk | 35-60
tt3083890 | Nasıl Yapılmış: Rüya Arabalar | How It's Made: Dream Cars | 2013 | nasil yapilmis ruya arabalar | 18-60
tt0835010 | Nasıl Yapılmış | How It's Made | 2001 | nasil yapilmis | 18-60
tt20297790 | Robert Downey Jr.'ın Rüya Arabaları | Downey's Dream Cars | 2023 | robert downey jr in ruya arabalari | 35-60
tt2838492 | Ağaç Ev Ustaları | Treehouse Masters | 2013 | agac ev ustalari | 35-60
tt10233836 | Adam Savage ile Çılgın Tasarımlar | Savage Builds | 2019 | adam savage ile cilgin tasarimlar | 35-60
tt11252544 | İnsan Ayıya Karşı | Man vs. Bear | 2019 | insan ayiya karsi | 35-60
tt5599116 | Amerikan Devleri | American Titans | 2015 | amerikan devleri | 35-60
tt3952194 | NASA'nın Açıklanamayan Dosyaları | NASA's Unexplained Files | 2012 | nasa nin aciklanamayan dosyalari | 35-60
tt8362844 | Megan Fox ile Kayıp Efsaneler | Legends of the Lost with Megan Fox | 2018 | megan fox ile kayip efsaneler | 35-60
tt3432424 | İnsan Avı | Manhunt | 2014 | insan avi | 35-60
tt13836312 | California İtfaiyesi | Cal Fire | 2021 | california itfaiyesi | 35-60
tt11867592 | Bermuda Şeytan Üçgeni Laneti | Curse of the Bermuda Triangle | 2020 | bermuda seytan ucgeni laneti | 35-60
tt12605558 | Dinozor Avcıları | Dino Hunters | 2020 | dinozor avcilari | 35-60
tt13440300 | Kötülük Yanıbaşımda: Gölgeler | Evil Lives Here: Shadows of Death | 2020 | kotuluk yanibasimda golgeler | 35-60
tt29372006 | Kötülük Yanıbaşımda: Katil Anlatıyor | Evil Lives Here: The Killer Speaks | 2023 | kotuluk yanibasimda katil anlatiyor | 35-60
tt5784958 | Amerikan Canavarı | American Monster | 2016 | amerikan canavari | 35-60
tt10836794 | Cinayet Kayıtları | The Murder Tapes | 2019 | cinayet kayitlari | 35-60
tt4111430 | En Kötü Kâbusun | Your Worst Nightmare | 2014 | en kotu kabusun | 35-60
tt3691462 | Kusursuz Cinayet | The Perfect Murder | 2014 | kusursuz cinayet | 35-60
tt13530014 | Bir Katilin Alametleri | Signs of a Psychopath | 2020 | bir katilin alametleri | 18-60
tt5594440 | People Dergisi Araştırıyor | People Magazine Investigates | 2016 | people dergisi arastiriyor; sevil atasoy ile people dergisi arastiriyor | 35-60
tt1705096 | Ben Kiminle Evlenmişim? | Who the (Bleep) Did I Marry? | 2010 | ben kiminle evlenmisim | 18-60
tt7643900 | Cinayet Şehri | Homicide City | 2018 | cinayet sehri | 35-60
tt3044834 | Unutulmaz Cinayetler | A Crime to Remember | 2013 | unutulmaz cinayetler | 35-60
tt26742875 | Acımasız Kızlar | Mean Girl Murders | 2023 | acimasiz kizlar | 35-60
tt11595618 | Amerikan Dedektif | American Detective with Lt. Joe Kenda | 2021 | amerikan dedektif | 35-60
tt10810428 | Şeytan İşi | The Devil You Know | 2019 | seytan isi | 35-60
tt8241514 | Açık Dosyalar | Still a Mystery | 2018 | acik dosyalar | 35-60
tt10732758 | Ölüm Bizi Ayırana Dek | Til Death Do Us Part | 2019 | olum bizi ayirana dek | 35-60
tt1420152 | Tam Paçayı Kurtarıyordum Ki | I (Almost) Got Away with It | 2010 | tam pacayi kurtariyordum ki | 35-60
tt5934392 | Jane Doe'yu Kim Öldürdü? | Who Killed Jane Doe? | 2016 | jane doe yu kim oldurdu | 35-60
tt27896931 | Natalia Grace'in Tuhaf Hikâyesi | The Curious Case of Natalia Grace | 2023 | natalia grace in tuhaf hikayesi; natalia grace in tuhaf hikayesi natalia anlatiyor; natalia grace in tuhaf hikayesi son perde | 35-100
tt26672508 | Playboy Cinayetleri | The Playboy Murders | 2023 | playboy cinayetleri | 35-60
tt3078774 | Güzellik Kraliçesi Cinayetleri | Beauty Queen Murders | 2013 | guzellik kralicesi cinayetleri | 35-60
tt5871246 | 1980'ler: En Ölümcül On Yıl | The 1980s: The Deadliest Decade | 2016 | 1980 ler en olumcul on yil | 35-60
tt9250894 | Ölümcül 90'lar | The 1990s: The Deadliest Decade | 2018 | olumcul 90 lar | 35-60
tt16742878 | Ken ve Barbie Katilleri | Ken and Barbie Killers: The Lost Murder Tapes | 2021 | ken ve barbie katilleri | 35-60
tt27618504 | Gölgenin Kıyısında | Behroop | 2023 | golgenin kiyisinda; behroop | 55-130
tt33543149 | Canım Kızlarım | Betiyaan | 2022 | canim kizlarim; betiyaan | 55-130
tt11609990 | Divane Gönlüm | Deewangi | 2019 | divane gonlum; deewangi | 55-130
tt38627191 | Sırça Saray | Aik Sitam Aur | 2022 | sirca saray; aik sitam aur | 55-130
tt20102264 | Kardelen | Meray Humnasheen | 2022 | kardelen; meray hamnasheen | 55-130
tt12718412 | Suskun Yüreğim | Ishqiya | 2020 | suskun yuregim; ishqiya | 55-130
tt21103602 | Senden Sonra | Habs | 2022 | senden sonra; habs | 55-130
tt14222454 | Yine de Sen | Pehli Si Muhabbat | 2021 | yine de sen; pehli si muhabbet | 55-130
tt35854707 | Kader Bizi Yazdı | Mann Mast Malang | 2025 | kader bizi yazdi; mann mast malang | 55-130
tt7516210 | Cariye | The King's Woman | 2017 | cariye; the king woman | 55-130
tt4346362 | Heidi | Heidi | 2015 | heidi | 18-30
tt3072988 | Vikingler Viki | Vic the Viking | 2013 | vikingler viki | 10-30
tt2203143 | Mia ve Ben | Mia and Me | 2012 | mia ve ben; mia and me; mia me | 18-30
tt0086815 | Thomas ve Arkadaşları | Thomas & Friends | 1984 | thomas ve arkadaslari; thomas ve arkadaslari turkiye | 4-12
tt12987396 | Küçük Tren Titipo | Titipo Titipo | 2019 | kucuk tren titipo; titipo turkish; titipo | 10-13
tt3496230 | ALVINNN!!! ve Sincaplar | Alvinnn!!! and the Chipmunks | 2015 | alvinnn ve sincaplar | 20-46
tt3968668 | Pororo | Pororo the Little Penguin | 2003 | pororo; pororo turkce; pororo turkish | 4-7
tt8673042 | Polly Pocket | Polly Pocket | 2018 | polly pocket; polly pocket turkce; polly pocket turkiye | 18-26
tt35459966 | Guinevere'in Şövalyeleri | Knights of Guinevere | 2025 | guinevere in sovalyeleri; knights of guinevere | 15-45
tt31558071 | Puslu Bölge | The Gaslight District | 2025 | puslu bolge; the gaslight district | 15-45
tt39392013 | Gameoverse | Gameoverse | 2026 | gameoverse | 15-45
tt0417311 | Code Lyoko | Code Lyoko | 2003 | code lyoko | 18-30
tt0367324 | Funky Cops | Funky Cops | 2003 | funky cops | 18-30
tt0278855 | Vikingler Viki (Klasik) | Vicky the Viking | 1974 | vikingler viki | 18-30
tt15816306 | Robot ARPO | ARPO: Robot Babysitter | 2021 | robot arpo; robot arpo turkce | 4-35
tt4196322 | Sevimli Ufaklıklar | Little People | 2016 | sevimli ufakliklar; little people; little people sevimli ufakliklar | 4-15
tt10051414 | AnimaCars | AnimaCars | 2018 | animacars; animaarabalar | 4-35
"""

# Yalnız `surum` kanallarında yayınlananlar. Adları ("Masum", "Kafes") başka kanallarda
# sıradan söz olabildiği için oralarda aranmaz.
_SURUMLU = """
tt3911870 | Ah Kalbim | Kumkum Bhagya | 2014 | ah kalbim; kumkum bhagya | 11-140
tt2300165 | Bir Garip Aşk | Iss Pyaar Ko Kya Naam Doon? | 2011 | bir garip ask | 11-140
tt3594220 | Sensiz Olmaz | Rangrasiya | 2013 | sensiz olmaz; rangrasiya; rang rasiya | 11-140
tt6814630 | Kördüğüm | Uttaran | 2008 | kordugum; uttaran | 11-140
tt2103372 | İkimizin Yerine | Balika Vadhu | 2008 | ikimizin yerine; balika vadhu | 11-140
tt1863997 | Masum | Saath Nibhaana Saathiya | 2010 | masum; saathiya | 11-140
tt13364380 | Bilmezler ki Kalbimdesin | Imlie | 2020 | bilmezler ki kalbimdesin; imlie | 11-140
tt4622278 | Bıçak Sırtı | Swaragini | 2015 | bicak sirti; swaragini | 11-140
tt5653500 | Benimsin | Beintehaa | 2013 | benimsin; beintehaa | 11-140
tt8620634 | Aşk Bir Rüya | Thapki Pyar Ki | 2015 | ask bir ruya; thapki pyaar ki; thapki pyar ki | 11-140
tt2939026 | Yalancı Bahar | Madhubala - Ek Ishq Ek Junoon | 2012 | yalanci bahar; madhubala | 11-140
tt3911894 | Kara Sevdam | Meri Aashiqui Tum Se Hi | 2014 | kara sevdam; meri aashiqui tum se hi | 11-140
tt6812456 | Kaderimsin | Kasam Tere Pyaar Ki | 2016 | kaderimsin; kasam tere pyaar ki | 11-140
tt5323298 | İntikam Ateşi | Naagin | 2015 | intikam atesi; naagin | 11-140
tt7690340 | Aşk Çıkmazı | Ishq Mein Marjawan | 2017 | ask cikmazi; ishq mein marjawan | 11-140
tt14878970 | Seni Severken | Bhagya Lakshmi | 2021 | seni severken; bhagya lakshmi | 11-140
tt18364628 | Gönül Sözüm | Parineetii | 2022 | gonul sozum; parineetii | 11-140
tt35288568 | Sana Her Baktığımda | Prem Leela | 2024 | sana her baktigimda; prem leela | 11-140
tt17065486 | Saklı Bahar | Sindoor Ki Keemat | 2021 | sakli bahar; sindoor ki keemat | 11-140
tt15234990 | Benim Masalım | Nath: Zewar Ya Zanjeer | 2021 | benim masalim; nath zewar ya zanjeer | 11-140
tt21346570 | Her Halimle Sev | Saavi Ki Savaari | 2022 | her halimle sev; saavi ki savaari | 11-140
tt13300018 | Benimle Kal | Molkki | 2020 | benimle kal; molkki | 11-140
tt2500352 | Zor Sevda | Qubool Hai | 2012 | zor sevda; qubool hai | 11-140
tt2942416 | Bahar Yeli | Punar Vivaah | 2012 | bahar yeli; punar vivah | 11-140
tt29276069 | Gir Dünyama | Tose Nainaa Milaai Ke | 2023 | gir dunyama; tose naina milaaki ke; tose nainaa milaai ke | 11-140
tt5328326 | Savaşçı | Suryaputra Karn | 2015 | savasci; suryaputra karn | 11-140
tt8806456 | Alaaddin | Aladdin: Naam Toh Suna Hoga | 2018 | alaaddin; aladdin; naam toh suna hoga; aladdin naam toh suna hoga | 11-140
tt3550730 | Sev Yeter | Yeh Hai Mohabbatein | 2013 | sev yeter; yeh hai mohabbatein | 11-140
tt1876868 | Yaralı Kalbim | Geet | 2010 | yarali kalbim; geet; geet hui sabse parayi | 11-140
tt2764752 | İki Yabancı | Saraswatichandra | 2013 | iki yabanci; saraswatichandra | 11-140
tt3892312 | Deli Divane | Sapna Babul Ka... Bidaai | 2007 | deli divane; bidaai | 11-140
tt2570866 | Can Yoldaşım | Diya Aur Baati Hum | 2011 | can yoldasim; diya aur baati hum | 11-140
tt5919848 | Güz Masalı | Dil Se Di Dua... Saubhagyavati Bhava? | 2011 | guz masali; dilse dil dua | 11-140
tt6585100 | Tatlı Bela | Iss Pyaar Ko Kya Naam Doon? Ek Baar Phir | 2013 | tatli bela | 11-140
tt2366915 | Candan Öte | Ek Hazaaron Mein Meri Behna Hai | 2011 | candan ote; ek hazaaron | 11-140
tt8747458 | Düşman Başına | Mere Angne Mein | 2015 | dusman basina; mere angne mein | 11-140
tt7112704 | Adına Aşk Diyorlar | Yeh Rishta Kya Kehlata Hai | 2009 | adina ask diyorlar; yeh rishta kya kehlata hai | 11-140
tt8531380 | Aşk Ağlatır | Silsila Badalte Rishton Ka | 2018 | ask aglatir; silsila | 11-140
tt13199422 | Kafes (Esir Gelin) | Pinjara Khubsurti Ka | 2020 | kafes; esir gelin; pinjara khubsurti ka; pinjara | 11-140
tt3084150 | Hz. Yusuf | Prophet Joseph | 2008 | hz yusuf | 11-140
tt31861620 | Kalbim Sana Emanet | Aku Mencintaimu karena Allah | 2024 | kalbim sana emanet; aku mencintaimu karena allah | 11-140
tt7684034 | Yazgının Ötesinde | Baaghi | 2017 | yazginin otesinde; baaghi | 11-140
tt10461426 | Yeniden Başlasak (Evlatlarım İçin) | Choti Sarrdaarni | 2019 | yeniden baslasak; evlatlarim icin; choti sarrdaarni | 11-140
tt7915114 | Cesur Yürek | Udaan | 2014 | cesur yurek | 11-140
tt7731532 | Kalpten Kalbe (Kiralık Anne) | Dil Se Dil Tak | 2017 | kalpten kalbe; kiralik anne | 11-140
tt7147670 | Alın Yazım | Kundali Bhagya | 2017 | alin yazim | 11-140
tt2282359 | Baş Tacım | Pavitra Rishta | 2009 | bas tacim; pavitra rishta | 11-140
tt7060662 | Chandrakanta | Chandrakanta | 2017 | chandrakanta | 11-140
tt7651284 | Hayalet Sevgilim | Ek Deewaana Tha | 2017 | hayalet sevgilim; ek deewaana tha | 11-140
tt13855868 | Deli Kalp | Bawara Dil | 2021 | deli kalp; bawara dil | 11-140
tt6193550 | Tutku | Beyhadh | 2016 | tutku; beyhadh | 11-140
tt9168160 | Bambaşka Biri | Patiala Babes | 2018 | bambaska biri; patiala babes | 11-140
tt11591574 | Pinky'nin Aşk Hikâyesi | Naati Pinky Ki Lambi Love Story | 2020 | pinky nin ask hikayesi; naati pinky | 11-140
tt11079416 | Tesadüfen Aşk | Shubharambh | 2019 | tesadufen ask; shubharambh | 11-140
tt7275814 | Aşkın Cazibesi | Yeh Moh Moh Ke Dhaage | 2017 | askin cazibesi; yeh moh moh ke dhaage | 11-140
tt7134830 | Kaybolan Yıllar | Itna Karo Na Mujhe Pyaar | 2014 | kaybolan yillar; itna karo na mujhe pyaar | 11-140
tt7632824 | Koruyucu Melek | Rishta Likhenge Hum Naya | 2017 | koruyucu melek; rishta likhenge hum naya | 11-140
tt6114506 | Ölene Dek | Ek Duje Ke Vaaste | 2016 | olene dek; ek duje ke vaaste | 11-140
tt2429834 | Doktorlar (Hint) | Kuch Toh Log Kahenge | 2011 | doktorlar; kuch toh log kahenge | 11-140
tt8175958 | Çocukluk Aşkım | Yeh Pyaar Nahi Toh Kya Hai | 2018 | cocukluk askim; yeh pyaar nahi toh kya hai | 11-140
tt5697728 | Aşkın İki Hali | Kuch Rang Pyar Ke Aise Bhi | 2016 | askin iki hali; kuch rang pyar ke aise bhi | 11-140
tt7998170 | Yarım Elma | Jaat Ki Jugni | 2017 | yarim elma; jaat ki jugni | 11-140
tt8832194 | Biz Ayrılamayız | Ek Rishta Saajhedari Ka | 2016 | biz ayrilamayiz | 11-140
tt16218258 | Acil Durum Aşk | Dhadkan Zindaggi Kii | 2021 | acil durum ask; dhadkan zindagi kii | 11-140
tt1934806 | Sasural Simar Ka | Sasural Simar Ka | 2011 | sasural simar ka | 11-140
tt14046022 | Düş Peşinde | Udaariyaan | 2021 | dus pesinde; udaariyaan | 11-140
tt8805994 | Kız Kardeşler | Shastri Sisters | 2014 | kiz kardesler; shastri sisters | 11-140
tt13085534 | Sözüm Var Sevdaya | Ghum Hai Kisikey Pyaar Meiin | 2020 | sozum var sevdaya; ghum hai kisikey pyaar meiin | 11-140
tt13937912 | Seninle Yeniden | Mehndi Hai Rachne Waali | 2021 | seninle yeniden; mehndi hai rachne waali | 11-140
tt6856948 | Aşk Yakar | Zindagi Ki Mehek | 2016 | ask yakar; zindagi ki mehek | 11-140
tt14302350 | İki Kız Kardeş | Sasural Simar Ka 2 | 2021 | iki kiz kardes; sasural simar ka 2 | 11-140
tt7383658 | Bir Gönül Hikâyesi | Yeh Un Dinon Ki Baat Hai | 2017 | bir gonul hikayesi; yeh un dinon ki baat hai | 11-140
tt4165798 | Hayat Arkadaşım | Humsafars | 2014 | hayat arkadasim; humsafars | 11-140
tt3437690 | Unutmayacağım | Main Naa Bhoolungi | 2013 | unutmayacagim; main naa bhoolungi | 11-140
tt11591580 | Aşka Tutsak | Barrister Babu | 2020 | aska tutsak; askin kanunu; barrister babu | 11-140
"""

# Dizinin kanalında tek video olarak yayınlanan özel bölüm ve filmler
_FILMLER = """
tt12816348 | Mucize: New York | Miraculous World: New York, United HeroeZ | 2020 | miraculous new york; mucize new york; new york birlesmis kahramanlar | 45-75
tt12816634 | Mucize: Şanghay | Miraculous World: Shanghai, the Legend of Ladydragon | 2021 | miraculous sangay; mucize sangay; ladydragon efsanesi; miraculous shanghai | 45-75
tt29259099 | Mucize: Paris | Miraculous World: Paris, Tales of Shadybug and Claw Noir | 2023 | miraculous paris; mucize paris; miraculous world paris | 40-75
"""


def _oku(tablo: str, film: bool) -> list[Yapim]:
    out = []
    for s in tablo.strip().splitlines():
        kimlik, ad, ozgun, yil, adlar, sure = (x.strip() for x in s.split(" | "))
        a, b = sure.split("-")
        out.append(Yapim(kimlik, ad, ozgun, int(yil), tuple(x.strip() for x in adlar.split(";")), int(a), int(b), film))
    return out


_surumlu = _oku(_SURUMLU, False)
YAPIMLAR: list[Yapim] = _oku(_TABLO, False) + _surumlu + _oku(_FILMLER, True)
SURUMLU = frozenset(y.kimlik for y in _surumlu)
# "Hint ve Asya dizileri" satırı: bunlara ek olarak Pakistan, Tayland ve Çin dizileri
ASYA = SURUMLU | frozenset(
    "tt24854896 tt21982558 tt27618504 tt33543149 tt11609990 tt38627191 tt20102264 tt12718412 tt21103602 tt14222454 tt35854707 tt7516210".split()
)

# katalogda afişi olmayanlar: kanaldaki ilk videonun kapağı gösterilir
AFISSIZ = frozenset(
    "tt11237990 tt38349573 tt27618504 tt13499396 tt37522729 tt33543149 tt35660547 tt13066866 tt11372936 tt38627191 tt21103602 tt17374846 "
    "tt15977598 tt15202752 tt38235853 tt39059936 tt11876492 "
    "tt6814630 tt8620634 tt2939026 tt35288568 tt17065486 tt15234990 tt29276069 tt1876868 tt2366915 tt8747458 tt31861620 tt13855868 tt7275814 tt2429834 "
    "tt8832194 tt8805994 tt10223226 tt23470004".split()
)

# Bölüm kartında ("3. sezon 4. bölüm") yalnız sırası kataloğunkiyle aynı olduğu bakılarak
# doğrulanmış dizilerin dublajı gösterilir: kanalların çoğu başka sıra kullanıyor.
# Öbürlerinin bölümleri yine "Türkçe bölümler" listesinde.
SIRASI_AYNI = frozenset(
    "tt0421482 tt4648640 tt3364206 tt6979430 tt23839344 tt1659175 tt3604232 tt4481920 tt0142055 tt0487849 tt17060886 tt32317692 tt31519390 "
    "tt3469050 tt6142940 tt21034492 tt13990474 tt27610198 tt15599734 tt35459966 tt31558071 tt39392013".split()
)
# Sırası farklı ama bölümleri adlarından eşlenmiş olanlar: yapım → sezon → kanaldaki
# 1., 2., … bölümün katalogdaki numarası (0: karşılığı bilinmiyor ya da yok)
SIRASI_FARKLI = {
    "tt2580046": {
        1: (1, 9, 6, 25, 10, 5, 22, 3, 2, 24, 8, 21, 17, 12, 7, 4, 11, 20, 13, 23, 18, 0, 0, 16, 19, 26),
        2: (0, 3, 9, 2, 16, 7, 5, 4, 15, 11, 6, 10, 8, 14, 13, 12, 0, 21, 22, 19, 17, 23, 18, 24, 25, 0),
        3: (3, 4, 5, 1, 9, 2, 6, 10, 11, 7, 13, 24, 14, 15, 16, 20, 8, 17, 18, 19, 12, 21, 22, 23, 25, 26),
        4: (1, 2, 3, 4, 21, 5, 6, 7, 20, 13, 8, 9, 10, 11, 17, 15, 12, 14, 16, 24, 18, 19, 22, 23, 25, 26),
        5: (1, 2, 3, 4, 8, 5, 6, 7, *range(9, 27)),
    },
}

# başlığında adı ayrı yazılmadığı için tanınamayan özel bölümler: video → film
OZEL = {"Z_AbPoYzU1Q": "tt12816348", "bbKFZACl5WE": "tt12816634", "ty_OvJZNyOY": "tt29259099"}


class ElleFilm(NamedTuple):
    kimlik: str               # IMDb
    ad: str
    ozgun: str
    yil: int


# KANALLAR'daki film kanallarında başlığından dublajlı olduğu ya da adı anlaşılamayan filmler: video → film.
# Türkçe asıl sesi, süresi ve künyesi tek tek doğrulandı (12.2026).
FILMLER = {
    "lR6LUSsGkOo": ElleFilm("tt0163818", "Kiralık Katil", "Hitman", 1998),
    "4T726OAFonM": ElleFilm("tt14670094", "Acımasız", "Ruthless", 2023),
    "Ntbio9Q7v1s": ElleFilm("tt3165632", "5. Yolcu", "5th Passenger", 2017),
    "g7vi8s5SFQY": ElleFilm("tt0067824", "Büyük Patron", "The Big Boss", 1971),
    "9W_jy4umhE4": ElleFilm("tt2545692", "Tehlikeyle Burun Buruna", "Brush with Danger", 2014),
    "rrY7PIdzWbI": ElleFilm("tt20414228", "Manta, Manta: Legacy", "Manta Manta - Zwoter Teil", 2023),
    "OJA0oIElsow": ElleFilm("tt2905674", "Jurassic City", "Jurassic City", 2015),
}
