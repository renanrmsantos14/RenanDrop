"""E2E da despedida do RenanClip (Linux e Windows): RenanClip v0.0.16 real e RenanDrop, lado a lado.

Uso (só no GitHub Actions): python3 scripts/e2e-clip-legado.py <pasta dos binários> <pasta de saída>

Provas: com o RenanClip aberto a área fica em espera; quem segura a trava sem ser o RenanClip não é
encerrado; banco corrompido e falha no meio não deixam nada e o RenanClip volta; o histórico vem
igual, o original não muda e nada vai a outro aparelho; repetir não ressuscita o apagado; o início
automático sai e volta idêntico; o RenanClip antigo ainda abre com o que tinha.
"""
import hashlib, os, shutil, sqlite3, subprocess, sys, time, urllib.request
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import e2e_clip_common as t
from e2e_clip_common import check, until

# Mexe na trava e no início automático do RenanClip: nunca na máquina de alguém.
if os.environ.get("GITHUB_ACTIONS") != "true":
    sys.exit("só roda no GitHub Actions")
if len(sys.argv) != 3:
    sys.exit("uso: python3 scripts/e2e-clip-legado.py <pasta dos binários> <pasta de saída>")
WIN = os.name == "nt"
EXT = ".exe" if WIN else ""
BIN = os.path.abspath(sys.argv[1])
t.init(sys.argv[2])
root, OUT = t.root, t.OUT
APP, CLI = os.path.join(BIN, "renandrop" + EXT), os.path.join(BIN, "renandrop-cli" + EXT)
DISPLAY = ":93"
BASE = "https://github.com/renanrmsantos14/RenanClip/releases/download/v0.0.16/"
ARQ, SHA = ("renanclip-windows-x86_64.exe", "8f9d5c3e2a673552b9538188a24c6657df0b8c6f5c69d9e1cb052e8b652229fb") if WIN else \
    ("renanclip-linux-x86_64", "fbfdc3cad661ec384ce4c16333ad4fb69a7663cdf2f33b23af8ccc94198672d3")
DADOS, CFG = os.path.join(root, "renanclip-dados"), os.path.join(root, "xdg-config")
DB, TRAVA = os.path.join(DADOS, "renanclip.db"), os.path.join(DADOS, "renanclip.lock")
VELHO = os.path.join(root, "renanclip-bin", "renanclip" + EXT)
AMBIENTE = {"RENANCLIP_DATA_DIR": DADOS, "RENANCLIP_PORT": "47991", "RENANCLIP_TAILNET_PORT": "47992",
            "RENANCLIP_TAILSCALE": os.path.join(root, "sem-tailscale")}
if not WIN:
    AMBIENTE.update(XDG_CONFIG_HOME=CFG, DISPLAY=DISPLAY, GDK_BACKEND="x11", WEBKIT_DISABLE_COMPOSITING_MODE="1",
                    WEBKIT_DISABLE_DMABUF_RENDERER="1")
SEM_JANELA = {"creationflags": 0x08000000} if WIN else {}


def baixar():
    os.makedirs(os.path.dirname(VELHO))
    dados = urllib.request.urlopen(BASE + ARQ, timeout=120).read()
    if hashlib.sha256(dados).hexdigest() != SHA:
        sys.exit("o RenanClip baixado não é o v0.0.16 conhecido")
    with open(VELHO, "wb") as f:
        f.write(dados)
    os.chmod(VELHO, 0o755)


def abrir_velho():
    saida = open(os.path.join(OUT, "renanclip.log"), "ab")
    p = subprocess.Popen([VELHO, "--background"], env=dict(os.environ, **AMBIENTE), stdout=saida, stderr=saida, **SEM_JANELA)
    t.procs.append(p)
    return p


def fechar(p):
    p.kill()
    p.wait()


# ---------- início automático ----------

def inicio(apagar=False):
    """Valor do início automático do RenanClip (None se não há)."""
    if WIN:
        import winreg
        chave = r"Software\Microsoft\Windows\CurrentVersion\Run"
        with winreg.CreateKeyEx(winreg.HKEY_CURRENT_USER, chave, 0, winreg.KEY_READ | winreg.KEY_SET_VALUE) as k:
            try:
                if apagar:
                    return winreg.DeleteValue(k, "RenanClip")
                return winreg.QueryValueEx(k, "RenanClip")
            except FileNotFoundError:
                return None
    p = os.path.join(CFG, "autostart", "renanclip.desktop")
    if not os.path.exists(p):
        return None
    with open(p, "rb") as f:
        return f.read()


# ---------- banco ----------

CAMPOS = "id,kind,name,mime,size,text,ts,pinned,deleted,deleted_at,origin,ocr"


def sql(db, *comandos):
    c = sqlite3.connect(db, timeout=20)
    try:
        for texto, args in comandos:
            c.execute(texto, args)
        c.commit()
    finally:
        c.close()


def retrato(db):
    """Itens, conteúdos e ajustes do banco, lidos de uma cópia."""
    d = os.path.join(root, "retrato")
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
    for s in ("", "-wal"):
        if os.path.exists(db + s):
            shutil.copyfile(db + s, os.path.join(d, "x.db" + s))
    c = sqlite3.connect(os.path.join(d, "x.db"))
    try:
        return {"itens": c.execute(f"SELECT {CAMPOS} FROM items ORDER BY id").fetchall(),
                "blobs": dict(c.execute("SELECT id, data FROM blobs").fetchall()),
                "ajustes": sorted(c.execute("SELECT k, v FROM settings").fetchall())}
    finally:
        c.close()


def preencher():
    agora = int(time.time() * 1000)
    inc = "INSERT INTO items(id,kind,name,mime,size,text,ts,pinned,deleted,deleted_at,origin,ocr) VALUES(?,?,?,?,?,?,?,?,?,?,?,?)"
    linhas = [(f"t{i}", "text", "", "text/plain", 12, f"legado ação {i}", agora - i * 1000, int(i == 3), 0, 0, "origem", None) for i in range(30)]
    linhas += [("img1", "image", "print.png", "image/png", 4, None, agora - 5, 1, 0, 0, "origem", "texto lido"),
               ("arq1", "file", "nota.pdf", "application/pdf", 5, None, agora - 6, 0, 0, 0, "origem", None)]
    linhas += [(f"x{i}", "text", "", "", 0, None, agora - i, 0, 1, agora - i, "origem", None) for i in range(5)]
    sql(DB, *[(inc, l) for l in linhas],
        ("INSERT INTO blobs VALUES(?,?)", ("img1", b"\x89PNG")), ("INSERT INTO blobs VALUES(?,?)", ("arq1", b"%PDF-")))


GUARDA = """
import sys, time
if sys.platform == "win32":
    import ctypes
    k = ctypes.windll.kernel32
    k.CreateFileW.restype = ctypes.c_void_p
    k.CreateFileW.argtypes = [ctypes.c_wchar_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p, ctypes.c_uint32, ctypes.c_uint32, ctypes.c_void_p]
    h = k.CreateFileW(sys.argv[1], 0x40000000, 0, None, 3, 0, None)
    assert h not in (None, ctypes.c_void_p(-1).value)
else:
    import fcntl
    f = open(sys.argv[1], "r+b")
    fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
print("preso", flush=True)
time.sleep(600)
"""


def main():
    for n in (APP, CLI):
        if not os.path.exists(n):
            sys.exit(f"não achei {n}")
    if not WIN:
        t.procs.append(subprocess.Popen(["Xvfb", DISPLAY, "-screen", "0", "1280x800x24", "-nolisten", "tcp"], stderr=subprocess.DEVNULL))
        if not until(lambda: os.path.exists(f"/tmp/.X11-unix/X{DISPLAY[1:]}"), 15):
            sys.exit("Xvfb não subiu")
    baixar()
    inicio(apagar=True) if WIN else None
    pa, pb, ra, rb = (os.path.join(root, k) for k in ("pa", "pb", "ra", "rb"))
    for d in (pa, pb, ra, rb):
        os.makedirs(d)
    ca, cb = t.Cli(CLI, "PC Casa", 47871, pa, ra), t.Cli(CLI, "Aparelho B", 47872, pb, rb)
    t.pair(ca, cb)
    ca.quit(); cb.quit()

    # 1) o RenanClip real cria o banco e se põe no início automático; o teste o preenche
    velho = abrir_velho()
    check("RenanClip v0.0.16 abriu e entrou no início automático", until(lambda: os.path.exists(DB) and inicio(), 60), velho.poll())
    time.sleep(2)
    fechar(velho)
    auto = inicio()
    preencher()

    # 2) a trava com quem não é o RenanClip: espera, e ninguém é encerrado
    alheio = subprocess.Popen([sys.executable, "-c", GUARDA, TRAVA], stdout=subprocess.PIPE, text=True, **SEM_JANELA)
    t.procs.append(alheio)
    if alheio.stdout.readline().strip() != "preso":
        sys.exit("o programa de teste não prendeu a trava")
    a = t.App(APP, "PC Casa", pa, 47871, 47881, ra, env=AMBIENTE, logname="app-legado.log")
    b = t.Cli(CLI, "Aparelho B", 47872, pb, rb, clip=True)
    estado = lambda: a.status()["state"]
    legado = lambda: a.status()["legacy"]

    def traz():
        r = a.c("clip-legacy-import")
        if not r["ok"]:
            return {"error": r["error"], "result": None}
        return until(lambda: (lambda l: l if l["step"] is None and (l["error"] or l["result"]) else None)(legado()), 90) or \
            {"error": "não terminou", "result": None, **legado()}
    ids = lambda: {i["id"] for i in a.items()}
    check("trava presa ao abrir: a área nasce em espera", until(lambda: estado() == "standby", 60), a.logtext()[-300:])
    r = traz()
    check("quem não é o RenanClip não é encerrado", "programa que não é ele" in (r["error"] or "") and alheio.poll() is None and not ids(), r)
    fechar(alheio)
    check("trava solta: a área volta sozinha", until(lambda: estado() == "active", 20))

    # 3) banco corrompido
    bom = os.path.join(root, "bom.db")
    shutil.copyfile(DB, bom)
    with open(DB, "r+b") as f:
        f.write(b"lixo" * 2048)
    with open(DB, "rb") as f:
        ruim = f.read()
    r = traz()
    with open(DB, "rb") as f:
        igual = f.read() == ruim
    check("banco corrompido: recusa, sem trazer nada nem mexer nele", "histórico do RenanClip" in (r["error"] or "") and
          any(p in r["error"] for p in ("danificado", "abrindo a cópia")) and not ids() and igual, r)
    check("banco corrompido: o início automático fica", inicio() == auto and not legado()["can_undo"])
    shutil.copyfile(bom, DB)

    # 4) falha no meio com o RenanClip aberto: nada fica, e ele é reaberto
    sql(DB, ("CREATE TABLE b2(id TEXT PRIMARY KEY, data BLOB)", ()), ("INSERT INTO b2 SELECT id, data FROM blobs", ()),
        ("DROP TABLE blobs", ()), ("ALTER TABLE b2 RENAME TO blobs", ()), ("UPDATE blobs SET data=NULL WHERE id='arq1'", ()))
    velho = abrir_velho()
    check("RenanClip aberto: a área entra em espera", until(lambda: estado() == "standby", 30))
    time.sleep(3)
    antes = retrato(DB)
    r = traz()
    check("falha no meio: dá erro e não traz nada", "imagem ou arquivo ilegível" in (r["error"] or "") and not ids() and not r["imported"], r)
    check("falha no meio: o RenanClip foi encerrado e reaberto", velho.poll() is not None and "foi reaberto" in (r["error"] or "") and r["running"], r)
    check("falha no meio: o original segue igual", retrato(DB) == antes)
    check("falha no meio: o início automático fica", inicio() == auto and not r["can_undo"])
    velho.wait()

    # 5) agora vale: com ele aberto, traz tudo
    sql(DB, ("UPDATE blobs SET data=? WHERE id='arq1'", (b"%PDF-",)))
    time.sleep(1)
    antes = retrato(DB)
    r = traz()
    vivos = [l for l in antes["itens"] if not l[8]]
    res = r["result"] or {}
    check("trouxe o histórico", not r["error"] and res.get("trazidos") == len(vivos) and res.get("fixados") == 2 and
          res.get("lapides") == 5, r)
    veio = retrato(os.path.join(pa, "clip", "historico.db"))
    corta = lambda ls: [l[:10] + l[11:] for l in ls]  # sem a origem, que passa a ser este PC
    check("mesmas linhas dos dois lados", corta(veio["itens"]) == corta(antes["itens"]), (len(veio["itens"]), len(antes["itens"])))
    check("mesmas imagens e arquivos", veio["blobs"] == antes["blobs"])
    check("nenhuma linha do original mudou", retrato(DB) == antes)
    check("o RenanClip foi encerrado e a área voltou", until(lambda: not legado()["running"] and estado() == "active", 20), r)
    check("saiu do início automático", inicio() is None and r["can_undo"] and not r["warning"], r["warning"])
    check("ligado ao outro aparelho", until(lambda: any(d["connected"] for d in a.status()["devices"]), 60), a.status())
    time.sleep(8)
    while not b.q.empty():
        b.q.get_nowait()
    b.cmd("clip-list")
    la = b.wait("clip_list", t=20)["items"]
    meus = {l[0] for l in antes["itens"]}
    check("nada do importado foi a outro aparelho", not [i["id"] for i in la if i["id"] in meus], len(la))

    # 6) apagar aqui e repetir não traz de volta
    total = len(ids())
    check("apagou um item", a.c("clip-delete:t1")["ok"] and "t1" not in ids())
    r = traz()
    check("repetir não duplica nem ressuscita", not r["error"] and r["result"]["trazidos"] == 0 and len(ids()) == total - 1 and
          "t1" not in ids(), r)

    # 7) desfazer e voltar ao antigo
    check("desfazer devolve o início automático idêntico", a.c("clip-legacy-undo")["ok"] and inicio() == auto, (inicio(), auto))
    check("não há mais o que desfazer", not legado()["can_undo"])
    velho = abrir_velho()
    check("RenanClip reaberto: a área entra em espera", until(lambda: estado() == "standby", 30))
    time.sleep(3)
    check("o RenanClip tem o histórico que tinha", retrato(DB)["itens"] == antes["itens"])
    fechar(velho)
    check("RenanClip fechado: a área volta", until(lambda: estado() == "active", 20))
    b.quit()
    a.stop()
    t.finish()


main()
