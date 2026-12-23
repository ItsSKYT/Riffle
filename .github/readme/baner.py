# Sklada baner README: python .github/readme/baner.py  (wymaga Edge i Pillow)
import base64, math, os, pathlib, random, re, subprocess, tempfile, urllib.request
from PIL import Image
ROOT = pathlib.Path(__file__).resolve().parents[2]
b64 = lambda b: base64.b64encode(b).decode()
css = urllib.request.urlopen(urllib.request.Request("https://fonts.googleapis.com/css2?family=Outfit:wght@700", headers={"User-Agent": "generic"})).read().decode()
outfit = b64(urllib.request.urlopen(re.search(r"https://[^)]+", css)[0]).read())
font = lambda n: b64((ROOT / f"assets/fonts/{n}.ttf").read_bytes())
logo = (ROOT / "assets/logo.svg").read_text(encoding="utf8")
icon = lambda n, s=18: re.sub(r'width="24"\s+height="24"', f'width="{s}" height="{s}"', (ROOT / f"assets/icons/{n}.svg").read_text())

def cover(seed):
    """Abstrakcyjna okladka w odcieniach szarosci."""
    r = random.Random(seed); a, b = r.choice([("#111", "#eee"), ("#e8e8e8", "#161616"), ("#3a3a3a", "#f4f4f4"), ("#bdbdbd", "#0d0d0d")])
    k = seed % 6; s = f'<rect width="100" height="100" fill="{a}"/>'
    if k == 0: s += "".join(f'<circle cx="50" cy="100" r="{q}" fill="none" stroke="{b}" stroke-width="5"/>' for q in range(12, 96, 12))
    if k == 1: s += f'<circle cx="62" cy="40" r="27" fill="{b}"/><path d="M0 72L100 54V100H0Z" fill="{b}" opacity=".45"/>'
    if k == 2: s += "".join(f'<rect x="{8+i*11}" y="{50-h}" width="6" height="{2*h}" rx="3" fill="{b}"/>' for i, h in enumerate([8, 20, 34, 26, 40, 30, 16, 9]))
    if k == 3: s += "".join(f'<path d="M0 {y}Q25 {y-16} 50 {y}T100 {y}" fill="none" stroke="{b}" stroke-width="4"/>' for y in range(14, 104, 12))
    if k == 4: s += f'<path d="M0 100L100 0V100Z" fill="{b}"/><circle cx="32" cy="32" r="13" fill="{b}"/>'
    if k == 5: s += "".join(f'<circle cx="{14+x*18}" cy="{14+y*18}" r="{2+1.4*((x*y+x)%5)}" fill="{b}"/>' for x in range(5) for y in range(5))
    return f'<svg class="cov" viewBox="0 0 100 100">{s}</svg>'

names = [("Cichy port", "Lena Mróz"), ("Neon i deszcz", "Szklany Las"), ("Pół tonu niżej", "Kwartet Zero"), ("Ostatni tramwaj", "Iga Wolska"), ("Długie cienie", "Północ"), ("Papierowe miasto", "Tomek Rej")]
songs = [("Zanim wzejdzie", "Północ", "3:42"), ("Szum w kablach", "Szklany Las", "4:05"), ("Linia brzegu", "Lena Mróz", "2:58"), ("Winda na dach", "Kwartet Zero", "3:21"), ("Bez pośpiechu", "Iga Wolska", "4:36"), ("Drugi brzeg", "Tomek Rej", "3:10")]
nav = "".join(f'<b class="{"on" if i == 0 else ""}">{n}</b>' for i, n in enumerate(["Start", "Odkrywaj", "Radio", "Gatunki", "Biblioteka"]))
row = lambda o: "".join(f'<div class="card">{cover(i + o)}<b>{names[(i + o) % 6][0]}</b><i>{names[(i + o) % 6][1]}</i></div>' for i in range(6))
tracks = "".join(f'<div class="tr"><em>{i+1}</em>{cover(i+3)}<span><b>{s[0]}</b><i>{s[1]}</i></span><i>{s[2]}</i></div>' for i, s in enumerate(songs))
app = f'''<div class="app"><header><span class="lg">{logo}</span>{nav}<span class="se">{icon("search",16)} Szukaj muzyki</span><u></u>{icon("settings")}{icon("minus",16)}{icon("square",14)}{icon("x",16)}</header>
<h3>Wróć do słuchania</h3><div class="row">{row(0)}</div><h3>Najczęściej grane</h3><div class="trs">{tracks}</div>
<footer><div class="pr"></div>{cover(3)}<span><b>Zanim wzejdzie</b><i>Północ</i></span>{icon("heart-fill",17)}<u></u>{icon("shuffle",17)}{icon("skip-back-fill",19)}<span class="pl">{icon("pause-fill",19)}</span>{icon("skip-forward-fill",19)}{icon("repeat",17)}<u></u>{icon("list-music",18)}{icon("volume-2",18)}<span class="vol"></span></footer></div>'''
html = f'''<!doctype html><meta charset="utf-8"><style>
@font-face{{font-family:O;src:url(data:font/ttf;base64,{outfit});font-weight:700}}
@font-face{{font-family:B;src:url(data:font/ttf;base64,{font("Bricolage-700")})}}
@font-face{{font-family:F;src:url(data:font/ttf;base64,{font("Figtree-500")});font-weight:500}}
@font-face{{font-family:F;src:url(data:font/ttf;base64,{font("Figtree-700")});font-weight:700}}
*{{box-sizing:border-box;margin:0}}html,body{{background:transparent}}
body{{width:2048px;height:810px;overflow:hidden;position:relative;font-family:O;font-weight:700}}
.all{{position:absolute;inset:0;clip-path:polygon(0 0,100% 0,100% 605px,0 748px);background:#090909;overflow:hidden}}
.t{{position:absolute;transform:rotate(-4deg);transform-origin:0 0}}
.app{{width:1180px;height:800px;background:#0b0b0b;color:#f6f6f6;font:500 15px F;border-radius:14px;overflow:hidden;position:relative;border:1px solid #333}}
.app i{{font-style:normal;color:#a6a6a6;font-size:13px}}.app b{{font-weight:700;white-space:nowrap}}
header{{display:flex;align-items:center;gap:24px;height:62px;padding:0 24px}}header b{{color:#7c7c7c}}header b.on{{color:#fff}}header u,footer u{{flex:1}}.lg svg{{width:34px;height:34px;display:block}}
.se{{display:flex;gap:9px;align-items:center;background:#1d1d1d;border:1px solid #2c2c2c;border-radius:20px;padding:8px 60px 8px 14px;color:#a6a6a6}}
h3{{font:26px B;margin:20px 28px 14px}}.row{{display:flex;gap:18px;padding:0 28px}}.card{{flex:1;display:flex;flex-direction:column;gap:3px}}.card .cov{{border-radius:12px;margin-bottom:6px}}.cov{{display:block}}
.trs{{display:grid;grid-template-columns:1fr 1fr;gap:4px 24px;padding:0 28px}}.tr{{display:flex;align-items:center;gap:16px;height:64px}}.tr em{{font:28px B;width:28px;text-align:center}}.tr .cov{{width:46px;border-radius:7px}}.tr span,footer span{{display:flex;flex-direction:column;gap:3px}}.tr span{{flex:1}}
footer{{position:absolute;left:0;right:0;bottom:0;height:92px;background:#131313;display:flex;align-items:center;gap:18px;padding:0 24px}}footer .cov{{width:54px;border-radius:7px}}footer .pl{{width:50px;height:50px;border-radius:50%;background:#f6f6f6;color:#0b0b0b;align-items:center;justify-content:center}}
.pr{{position:absolute;left:0;top:0;height:4px;width:100%;background:linear-gradient(90deg,#f6f6f6 46%,#282828 0)}}.vol{{width:90px;height:18px;background:repeating-linear-gradient(90deg,#f6f6f6 0 4px,transparent 4px 8px);clip-path:polygon(0 72%,100% 0,100% 100%,0 100%)}}
.back{{left:-120px;top:-40px;opacity:.36}}.back .app{{zoom:2;width:1180px;border:0}}
.shade{{position:absolute;inset:0;background:linear-gradient(90deg,rgba(9,9,9,.45),rgba(9,9,9,.15) 60%,transparent)}}
.win{{left:1262px;top:148px}}.win .app{{zoom:.84;box-shadow:0 40px 90px #000,0 0 0 10px rgba(255,255,255,.05)}}
.logo{{left:72px;top:106px}}.logo svg{{width:270px;height:270px;filter:drop-shadow(0 0 2px #888) drop-shadow(0 18px 40px #000)}}
.name{{left:366px;top:122px;font-size:318px;letter-spacing:-.055em;line-height:1;color:#fff;text-shadow:0 14px 50px #000}}.name s{{text-decoration:none;color:#c9c9c9}}
.band{{left:-40px;top:680px;width:2200px;height:114px;background:#c9c9c9}}
.tag{{left:596px;top:540px;background:#0a0a0a;color:#fff;font-size:60px;letter-spacing:-.02em;padding:16px 44px 20px}}
.sub{{left:606px;top:668px;color:#0a0a0a;font-size:36px;display:flex;gap:48px;white-space:nowrap}}
</style><div class="all"><div class="t back">{app}</div><div class="shade"></div><div class="t win">{app}</div></div><div class="t band"></div><div class="t logo">{logo}</div><div class="t name">riffle<s>.</s></div><div class="t tag">Lekki klient Apple Music</div><div class="t sub"><span>Rust + GPUI</span><span>Windows</span><span>Logowanie przez Apple</span></div>'''
tmp = pathlib.Path(tempfile.mkdtemp()); (tmp / "b.html").write_text(html, encoding="utf8")
edge = next(p for p in (os.path.expandvars(r"%ProgramFiles(x86)%\Microsoft\Edge\Application\msedge.exe"), os.path.expandvars(r"%ProgramFiles%\Microsoft\Edge\Application\msedge.exe")) if os.path.exists(p))
subprocess.run([edge, "--headless", "--disable-gpu", "--hide-scrollbars", f"--user-data-dir={tmp / 'p'}", "--default-background-color=00000000", "--window-size=2048,810", "--virtual-time-budget=3000", f"--screenshot={tmp / 'b.png'}", (tmp / "b.html").as_uri()], check=True, timeout=50, capture_output=True)
im = Image.open(tmp / "b.png").convert("RGBA").crop((0, 0, 2048, 810)); im.save(pathlib.Path(__file__).with_name("baner.webp"), quality=90, method=6)
