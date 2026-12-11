"""E2E da área de transferência no Windows: o app (perfil A) e o renandrop-cli com --clip (perfil B).

Uso (runner windows-latest, sessão de desktop interativa):
  python scripts/e2e-clip-windows.py <pasta com renandrop.exe e renandrop-cli.exe> <pasta de saída>

A área de transferência do Windows é única por sessão: um lado é o app (que a observa e aplica) e
o outro é o CLI, que só fala com o histórico. Prova texto e imagem nos dois sentidos, sem eco, pausa.
"""
import os, random, re, struct, subprocess, sys, time, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_clip_common as t
from e2e_clip_common import check, until

if len(sys.argv) != 3:
    sys.exit("uso: python scripts/e2e-clip-windows.py <pasta dos .exe> <pasta de saída>")
BIN = os.path.abspath(sys.argv[1])
t.init(sys.argv[2])
APP, CLI = os.path.join(BIN, "renandrop.exe"), os.path.join(BIN, "renandrop-cli.exe")
root, OUT = t.root, t.OUT
NOWIN = 0x08000000


def ps(script, sta=False, t_=40):
    args = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass"] + (["-STA"] if sta else []) + ["-Command", script]
    r = subprocess.run(args, capture_output=True, text=True, timeout=t_, creationflags=NOWIN)
    return r.stdout.strip()


def png_file(path, w, h, seed):
    rows = []
    for y in range(h):
        row = bytearray(b"\x00")
        for x in range(w):
            row += bytes(((x * 3 + seed) % 256, (y * 5 + seed) % 256, (x + y + seed) % 256))
        rows.append(bytes(row))
    raw = b"".join(rows)
    def chunk(k, d):
        c = struct.pack(">I", len(d)) + k + d
        return c + struct.pack(">I", zlib.crc32(k + d) & 0xFFFFFFFF)
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) +
                           chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    return path


def list_b(cli, query=""):
    while not cli.q.empty():
        cli.q.get_nowait()
    cli.cmd(f"clip-list {query}".strip())
    return cli.wait("clip_list", t=20)["items"]


def main():
    for n in (APP, CLI):
        if not os.path.exists(n):
            sys.exit(f"não achei {n}")
    pa, pb, ra, rb = (os.path.join(root, k) for k in ("pa", "pb", "ra", "rb"))
    for d in (pa, pb, ra, rb):
        os.makedirs(d)
    ca = t.Cli(CLI, "PC Casa", 47851, pa, ra)
    cb0 = t.Cli(CLI, "Aparelho B", 47852, pb, rb)
    t.pair(ca, cb0)
    ca.quit(); cb0.quit()

    app_log = os.path.join(OUT, "app.log")
    a = t.App(APP, "PC Casa", pa, 47851, 47861, ra, logname="app.log")
    b = t.Cli(CLI, "Aparelho B", 47852, pb, rb, clip=True)
    ok = until(lambda: (lambda s: s["state"] == "active" and any(d["connected"] for d in s["devices"]))(a.status()), 90, 1)
    check("app ativo e conectado ao outro lado", ok, a.status() if a.p.poll() is None else "app morreu")

    # texto: app -> B
    txt = f"texto-win-{random.randrange(10**8)}"
    ps(f"Set-Clipboard -Value '{txt}'")
    check("texto copiado no app chega no histórico de B", until(lambda: any(i["text"] == txt for i in list_b(b)), 30, 1))
    # texto: B -> app
    txt2 = f"volta-win-{random.randrange(10**8)}"
    b.cmd(f"clip-copy {txt2}")
    check("texto copiado em B chega na área do app", until(lambda: ps("Get-Clipboard -Raw").strip() == txt2, 30, 1),
          ps("Get-Clipboard -Raw"))
    time.sleep(6)
    check("texto sem eco (uma vez em cada lado)",
          sum(i["text"] == txt2 for i in a.items()) == 1 and sum(i["text"] == txt2 for i in list_b(b)) == 1 and
          sum(i["text"] == txt for i in a.items()) == 1)

    # o que chegou e foi aplicado nunca é lido de volta como cópia nova; o copiado de verdade é
    copied = lambda: set(re.findall(r"clip: copiado aqui (\w+)", a.logtext()))
    by_text = lambda v: {i["id"] for i in a.items() if i["text"] == v}
    check("o app leu o texto copiado aqui", by_text(txt) and by_text(txt) <= copied(), copied())
    check("o app não leu de volta o texto recebido", by_text(txt2) and not by_text(txt2) & copied(), copied())

    # imagem: app -> B
    img1 = png_file(os.path.join(root, "i1.png"), 64, 48, 10)
    set_img = ("Add-Type -AssemblyName System.Windows.Forms,System.Drawing; "
               "$i=[System.Drawing.Image]::FromFile('{p}'); [System.Windows.Forms.Clipboard]::SetImage($i); $i.Dispose()")
    ps(set_img.format(p=img1), sta=True)
    imgs = lambda items: [i for i in items if i["kind"] == "image"]
    check("imagem copiada no app chega em B", until(lambda: len(imgs(list_b(b))) >= 1, 30, 1))
    ids1 = {i["id"] for i in imgs(a.items())}
    check("o app leu a imagem copiada aqui", len(ids1) == 1 and ids1 <= copied(), copied())
    # imagem: B -> app
    img2 = png_file(os.path.join(root, "i2.png"), 80, 40, 99)
    b.cmd(f"clip-image {img2}")
    dims = lambda: ps("Add-Type -AssemblyName System.Windows.Forms; $i=[System.Windows.Forms.Clipboard]::GetImage(); "
                      "if($i){ '{0}x{1}' -f $i.Width,$i.Height }", sta=True)
    check("imagem copiada em B chega na área do app (80x40)", until(lambda: dims() == "80x40", 30, 1), dims())
    time.sleep(6)
    check("imagem sem eco (duas imagens, uma vez cada, nos dois lados)",
          len(imgs(a.items())) == 2 and len(imgs(list_b(b))) == 2, f"A={len(imgs(a.items()))}")

    ids2 = {i["id"] for i in imgs(a.items())} - ids1
    check("o app não leu de volta a imagem recebida", len(ids2) == 1 and not ids2 & copied(), copied())

    # pausa no app
    a.c("clip-pause-on")
    pz = f"pausado-win-{random.randrange(10**8)}"
    ps(f"Set-Clipboard -Value '{pz}'")
    time.sleep(6)
    check("com o app pausado, B não recebe", not any(i["text"] == pz for i in list_b(b)))
    a.c("clip-pause-off")
    # B copia durante a pausa do app: não aplica
    a.c("clip-pause-on")
    pz2 = f"pausado2-win-{random.randrange(10**8)}"
    b.cmd(f"clip-copy {pz2}")
    time.sleep(6)
    check("com o app pausado, nada é aplicado na área", ps("Get-Clipboard -Raw").strip() != pz2)
    check("com o app pausado, nada entra nele", not any(i["text"] == pz2 for i in a.items()))
    a.c("clip-pause-off")
    until(lambda: any(d["connected"] for d in a.status()["devices"]), 60, 1)
    pz3 = f"retomado-win-{random.randrange(10**8)}"
    b.cmd(f"clip-copy {pz3}")
    check("retomado, volta a chegar", until(lambda: ps("Get-Clipboard -Raw").strip() == pz3, 30, 1))
    a.stop(); b.quit()
    t.finish()


main()
