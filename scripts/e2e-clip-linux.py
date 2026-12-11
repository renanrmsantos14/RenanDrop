"""E2E da área de transferência no Linux: dois apps em dois Xvfb, pareados.

Uso: python3 scripts/e2e-clip-linux.py <pasta com renandrop e renandrop-cli> <pasta de saída>

Provas: texto e imagem copiados em A (xclip) chegam em B (xclip -o); a imagem não volta duplicada;
pausa; OCR; a lista rápida abre pelo atalho global (print) e fecha; subida que morre não vira
ciclo (área desligada) e o envio de arquivos segue. Código 0 só se tudo passar.
"""
import hashlib, io, os, random, re, subprocess, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_clip_common as t
from e2e_clip_common import check, log, until

if len(sys.argv) != 3:
    sys.exit("uso: python3 scripts/e2e-clip-linux.py <pasta dos binários> <pasta de saída>")
BIN = os.path.abspath(sys.argv[1])
t.init(sys.argv[2])
APP, CLI = os.path.join(BIN, "renandrop"), os.path.join(BIN, "renandrop-cli")
root, OUT = t.root, t.OUT
DA, DB = ":90", ":91"
WEB = {"WEBKIT_DISABLE_COMPOSITING_MODE": "1", "WEBKIT_DISABLE_DMABUF_RENDERER": "1", "RENANDROP_TEST_OCR_DELAY": "1",
       "GDK_BACKEND": "x11"}


def xvfb(d):
    p = subprocess.Popen(["Xvfb", d, "-screen", "0", "1280x800x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL)
    t.procs.append(p)
    if not until(lambda: os.path.exists(f"/tmp/.X11-unix/X{d[1:]}"), 15):
        sys.exit(f"Xvfb {d} não subiu")


def xcopy(display, data, mime=None, text=None):
    env = dict(os.environ, DISPLAY=display)
    args = ["xclip", "-selection", "clipboard"] + (["-t", mime] if mime else []) + ["-i"]
    p = subprocess.Popen(args, stdin=subprocess.PIPE, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    p.stdin.write(data)
    p.stdin.close()
    time.sleep(0.4)  # xclip fica em segundo plano segurando a seleção


def xpaste(display, mime=None):
    env = dict(os.environ, DISPLAY=display)
    args = ["xclip", "-selection", "clipboard"] + (["-t", mime] if mime else []) + ["-o"]
    r = subprocess.run(args, env=env, capture_output=True, timeout=10)
    return r.stdout if r.returncode == 0 else b""


def make_png(path, text):
    from PIL import Image, ImageDraw, ImageFont
    img = Image.new("RGB", (900, 220), "white")
    d = ImageDraw.Draw(img)
    font = None
    for f in ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf"):
        if os.path.exists(f):
            font = ImageFont.truetype(f, 54)
            break
    d.text((30, 70), text, fill="black", font=font or ImageFont.load_default())
    img.save(path)
    return path


def pixels(png_bytes):
    from PIL import Image
    im = Image.open(io.BytesIO(png_bytes)).convert("RGB")
    return im.size, hashlib.sha256(im.tobytes()).hexdigest()


def copied(app):
    """Ids que o app leu da área de transferência como cópia feita por outro programa."""
    return set(re.findall(r"clip: copiado aqui (\w+)", app.logtext()))


def main():
    for n in (APP, CLI):
        if not os.path.exists(n):
            sys.exit(f"não achei {n}")
    xvfb(DA)
    xvfb(DB)
    dirs = {k: os.path.join(root, k) for k in ("pa", "pb", "pc", "pd", "ra", "rb", "rc", "rd")}
    for d in dirs.values():
        os.makedirs(d)

    # 1) pareamento pelos CLIs (A-B e C-D), antes de qualquer app abrir a clip
    ca = t.Cli(CLI, "PC A", 47831, dirs["pa"], dirs["ra"])
    cb = t.Cli(CLI, "PC B", 47832, dirs["pb"], dirs["rb"])
    t.pair(ca, cb)
    cc = t.Cli(CLI, "PC C", 47833, dirs["pc"], dirs["rc"])
    cd = t.Cli(CLI, "PC D", 47834, dirs["pd"], dirs["rd"])
    t.pair(cc, cd)
    c_id = cc.ready["id"]
    ca.quit(); cb.quit(); cc.quit(); cd.quit()
    log("--", "pareado")

    # 2) dois apps, um por display
    a = t.App(APP, "PC A", dirs["pa"], 47831, 47841, dirs["ra"], env=dict(WEB, DISPLAY=DA))
    b = t.App(APP, "PC B", dirs["pb"], 47832, 47842, dirs["rb"], env=dict(WEB, DISPLAY=DB))

    def both_up():
        try:
            sa, sb = a.status(), b.status()
        except Exception:
            return False
        return sa["state"] == "active" and sb["state"] == "active" and \
            any(d["connected"] for d in sa["devices"]) and any(d["connected"] for d in sb["devices"])
    check("dois apps ativos e conectados", until(both_up, 90, 1), "")
    check("atalho global registrado em A", "atalho Ctrl+Alt+V registrado" in a.logtext(), a.logtext()[-300:])

    # 3) texto A -> B
    txt = f"texto-e2e-{random.randrange(10**8)}"
    xcopy(DA, txt.encode())
    got = until(lambda: xpaste(DB).decode(errors="replace") == txt, 20)
    check("texto copiado em A chega na área de B", got, xpaste(DB)[:80])
    check("texto uma vez em cada histórico", sum(1 for i in a.items() if i["text"] == txt) == 1 and
          sum(1 for i in b.items() if i["text"] == txt) == 1)

    # 4) texto B -> A (sentido contrário)
    txt2 = f"volta-e2e-{random.randrange(10**8)}"
    xcopy(DB, txt2.encode())
    check("texto copiado em B chega na área de A", until(lambda: xpaste(DA).decode(errors="replace") == txt2, 20))

    # 5) imagem A -> B, sem eco, OCR
    png = make_png(os.path.join(root, "amostra.png"), "Reuniao de conciliacao 4521")
    data = open(png, "rb").read()
    xcopy(DA, data, "image/png")
    want = pixels(data)
    got_img = until(lambda: (lambda b_: b_ and pixels(b_) == want)(xpaste(DB, "image/png")), 30)
    check("imagem copiada em A chega em B com os mesmos pixels", got_img)
    time.sleep(6)  # espera um eco, se existir
    ni = lambda app: sum(1 for i in app.items() if i["kind"] == "image")
    # O que chegou e foi aplicado nunca é lido de volta como cópia nova; o copiado de verdade é.
    ids = lambda app, f: {i["id"] for i in app.items() if f(i)}
    sent_a = ids(a, lambda i: i["text"] == txt or i["kind"] == "image")
    sent_b = ids(b, lambda i: i["text"] == txt2)
    check("sem eco: cada app só leu o que foi copiado no próprio display", len(sent_a) == 2 and len(sent_b) == 1 and
          copied(a) == sent_a and copied(b) == sent_b, f"A={copied(a)} B={copied(b)} esperado A={sent_a} B={sent_b}")
    check("imagem não volta duplicada", ni(a) == 1 and ni(b) == 1, f"A={ni(a)} B={ni(b)}")
    ocr_ok = until(lambda: any("4521" in (i.get("ocr") or "") for i in a.items() if i["kind"] == "image"), 60)
    check("OCR leu o texto da imagem em A", ocr_ok, [i.get("ocr") for i in a.items() if i["kind"] == "image"])

    # 6) pausa em A: nada sai nem chega
    a.c("clip-pause-on")
    check("pausa ligada em A", a.status()["state"] == "paused")
    pz = f"pausado-{random.randrange(10**8)}"
    xcopy(DA, pz.encode())
    time.sleep(6)
    check("com A pausado, B não recebe", not any(i["text"] == pz for i in b.items()) and xpaste(DB).decode(errors="replace") != pz)
    check("com A pausado, A não guarda", not any(i["text"] == pz for i in a.items()))
    pe = f"entrada-pausada-{random.randrange(10**8)}"
    xcopy(DB, pe.encode())
    time.sleep(6)
    check("com A pausado, B guarda a cópia dele", any(i["text"] == pe for i in b.items()))
    check("com A pausado, nada entra nem é aplicado em A", not any(i["text"] == pe for i in a.items()) and
          xpaste(DA).decode(errors="replace") != pe)
    a.c("clip-pause-off")
    check("pausa desligada em A", a.status()["state"] == "active")

    # 7) lista rápida pelo atalho global (processo filho) + print
    env_a = dict(os.environ, DISPLAY=DA)
    n0 = a.logtext().count("lista rápida aberta")
    subprocess.run(["xdotool", "key", "ctrl+alt+v"], env=env_a, timeout=10)
    opened = until(lambda: a.logtext().count("lista rápida aberta") > n0, 15)
    check("Ctrl+Alt+V abre a lista rápida (processo filho)", opened)
    pid = None
    m = re.findall(r"lista rápida aberta \(pid (\d+)\)", a.logtext())
    if m:
        pid = int(m[-1])
    time.sleep(6)  # a webview precisa desenhar
    subprocess.run(["import", "-display", DA, "-window", "root", os.path.join(OUT, "lista-rapida.png")], timeout=30)
    shot = os.path.join(OUT, "lista-rapida.png")
    check("print da lista rápida gravado", os.path.exists(shot) and os.path.getsize(shot) > 5000)
    alive = lambda: pid is not None and os.path.exists(f"/proc/{pid}")
    check("filho da lista rápida está vivo enquanto aberta", alive())
    n1 = a.logtext().count("lista rápida fechada")
    subprocess.run(["xdotool", "key", "ctrl+alt+v"], env=env_a, timeout=10)  # alterna: fecha
    closed = until(lambda: a.logtext().count("lista rápida fechada") > n1 and not alive(), 15)
    check("o atalho de novo fecha a lista e o filho morre", closed)

    # 8) subida que morre não vira ciclo; envio de arquivos segue
    json_cfg = os.path.join(dirs["pc"], "config.json")
    crash = t.App(APP, "PC C", dirs["pc"], 47833, 47843, dirs["rc"], env=dict(WEB, DISPLAY=DA, RENANDROP_TEST_CLIP_CRASH="1"),
                  logname="app-C-queda.log")
    crash.p.wait(timeout=60)
    check("com a queda simulada o app morre ao iniciar", crash.p.returncode not in (0, None), crash.p.returncode)
    marker = os.path.join(dirs["pc"], "clip-iniciando")
    check("marcador de subida ficou em disco", os.path.exists(marker))
    c2 = t.App(APP, "PC C", dirs["pc"], 47833, 47843, dirs["rc"], env=dict(WEB, DISPLAY=DA), logname="app-C-2.log")
    st = until(lambda: c2.status(), 40)
    check("segunda subida: app vivo com a área desligada (sem ciclo)", c2.p.poll() is None and st and st["state"] == "error", st)
    # o outro lado manda um arquivo; o app C recebe mesmo com a clip desligada
    cd2 = t.Cli(CLI, "PC D", 47834, dirs["pd"], dirs["rd"])
    f = os.path.join(root, "enviado.bin")
    open(f, "wb").write(os.urandom(300_000))
    sha = hashlib.sha256(open(f, "rb").read()).hexdigest()
    cd2.cmd(f"remote 127.0.0.1:47833")
    time.sleep(5)
    def got_file():
        for d, _, fns in os.walk(dirs["rc"]):
            for fn in fns:
                if hashlib.sha256(open(os.path.join(d, fn), "rb").read()).hexdigest() == sha:
                    return True
        return False
    cd2.cmd(f"send {c_id} {f}")
    ok_file = until(got_file, 30)
    if not ok_file:  # D pode ter acordado antes de C: tenta uma vez mais
        cd2.cmd(f"send {c_id} {f}")
        ok_file = until(got_file, 30)
    check("o envio de arquivos segue com a área desligada", ok_file)
    c2.c("clip-retry")
    st2 = until(lambda: (lambda s: s if s["state"] == "active" else None)(c2.status()), 30)
    check("\"tentar de novo\" abre a área", st2, st2)
    cd2.quit()
    for app in (a, b, c2):
        app.stop()
    t.finish()


main()
