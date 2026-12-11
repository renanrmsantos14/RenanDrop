"""E2E do instalador no Windows: portátil em Downloads, Setup por cima, atualização e desinstalação.

Uso (runner windows-latest; mexe no registro e em %LOCALAPPDATA%\\RenanDrop do usuário):
  python scripts/e2e-instalador-windows.py <renandrop.exe> <renandrop-cli.exe> <pasta A> <pasta B> <versão B> <saída>
A e B são saídas de scripts/pack-windows.sh: a versão instalada e a seguinte (build de depuração).
"""
import glob, json, os, re, shutil, signal, socket, subprocess, sys, time, winreg

EXE, CLI, A, B, VB, OUT = (os.path.abspath(p) if i != 4 else p for i, p in enumerate(sys.argv[1:7]))
os.makedirs(OUT, exist_ok=True)
NOWIN = 0x08000000
LOCAL, ROAM = os.environ["LOCALAPPDATA"], os.environ["APPDATA"]
ROOT = os.path.join(LOCAL, "RenanDrop")
INST = os.path.join(ROOT, "current", "renandrop.exe")
LNK = os.path.join(ROAM, r"Microsoft\Windows\Start Menu\Programs\RenanDrop.lnk")
RUN = r"Software\Microsoft\Windows\CurrentVersion\Run"
UNINST = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RenanDrop"
MENU = r"Software\Classes\Directory\shell\RenanDrop"
PORT = 47819
env = dict(os.environ, RENANDROP_LOG_FILE=os.path.join(OUT, "app.log"))
bad = []


def check(nome, ok, extra=""):
    print(("ok   " if ok else "FALHA"), nome, "" if ok else extra, flush=True)
    if not ok:
        bad.append(nome)
    return ok


def until(f, t=40):
    fim = time.time() + t
    while time.time() < fim:
        if f():
            return True
        time.sleep(0.5)
    return bool(f())


def reg(key, name=None):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as k:
            return winreg.QueryValueEx(k, name)[0] if name is not None else True
    except FileNotFoundError:
        return None


def ps(script):
    r = subprocess.run(["powershell.exe", "-NoProfile", "-Command", "[Console]::OutputEncoding=[Text.Encoding]::UTF8;" + script],
                       capture_output=True, text=True, encoding="utf8", timeout=60, creationflags=NOWIN)
    return r.stdout.strip()


def procs():
    return [l.strip().lower() for l in ps("(Get-Process renandrop* -ErrorAction SilentlyContinue).Path").splitlines() if l.strip()]


def listening():
    with socket.socket() as s:
        s.settimeout(1)
        return s.connect_ex(("127.0.0.1", PORT)) == 0


def stop_installed():
    """Encerra o app instalado pelo PID de quem escuta a porta de controle, conferindo o caminho."""
    pid = ps(f"(Get-NetTCPConnection -LocalPort {PORT} -State Listen -ErrorAction SilentlyContinue).OwningProcess | Select-Object -First 1")
    if not pid:
        return
    caminho = ps(f"(Get-Process -Id {pid}).Path")
    assert caminho.lower() == INST.lower(), f"a porta {PORT} é de {caminho}"
    os.kill(int(pid), signal.SIGTERM)
    until(lambda: not listening(), 20)


def control(cmd):
    tok = open(os.path.join(ROAM, "RenanDrop", "control.token")).read().strip()
    with socket.create_connection(("127.0.0.1", PORT), 5) as s:
        s.sendall((json.dumps({"token": tok, "paths": [], "cmd": cmd}) + "\n").encode())
        return s.recv(4096).decode().strip()


def version():
    try:
        t = open(os.path.join(ROOT, "current", "sq.version"), encoding="utf8").read()
        return re.search(r"<version>(.*?)</version>", t).group(1)
    except OSError:
        return None


def spawn(cmd, e=env):
    return subprocess.Popen(cmd, env=e, creationflags=NOWIN, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def release(dir_, pkg, key):
    """Release falso em disco: o pacote B e a assinatura dele com a chave `key`."""
    os.makedirs(dir_, exist_ok=True)
    nome = os.path.basename(pkg)
    dst = os.path.join(dir_, nome)
    shutil.copy(pkg, dst)
    subprocess.run([CLI, "sign", dst, "--key", key, "--version", VB], check=True, creationflags=NOWIN)
    url = lambda p: "file:///" + p.replace("\\", "/")
    json.dump({"tag_name": "v" + VB, "assets": [{"name": n, "browser_download_url": url(os.path.join(dir_, n))} for n in (nome, nome + ".sig")]},
              open(os.path.join(dir_, "latest.json"), "w"))
    return dst, url(os.path.join(dir_, "latest.json"))


def restart(u):
    stop_installed()
    try:
        os.remove(os.path.join(ROAM, "RenanDrop", "clip-iniciando"))
    except OSError:
        pass
    spawn([INST, "--hidden"], dict(env, RENANDROP_UPDATE_URL=u, RENANDROP_UPDATE_PUBKEY=pub))
    until(listening)
    time.sleep(3)


# 1. o portátil como é hoje: em Downloads, aberto, com a entrada Run dele
port_exe = os.path.join(os.environ["USERPROFILE"], "Downloads", "renandrop-windows-x86_64.exe")
os.makedirs(os.path.dirname(port_exe), exist_ok=True)
shutil.copy(EXE, port_exe)
spawn([port_exe, "--hidden"])
check("portátil abre e grava a entrada Run dele", until(lambda: port_exe.lower() in (reg(RUN, "RenanDrop") or "").lower() and listening()), reg(RUN, "RenanDrop"))

# 2. instalar por cima, com o portátil aberto
r = subprocess.run([glob.glob(os.path.join(A, "*Setup.exe"))[0], "--silent"], timeout=180, env=env, creationflags=NOWIN)
check("Setup termina sem erro", r.returncode == 0, r.returncode)
check("instalado em %LOCALAPPDATA%\\RenanDrop", os.path.isfile(INST))
check("portátil encerrado na instalação", until(lambda: port_exe.lower() not in procs(), 15), procs())
check("entrada Run trocada para o instalado", (reg(RUN, "RenanDrop") or "").lower() == f'"{INST}" --hidden'.lower(), reg(RUN, "RenanDrop"))
check("atalho no menu Iniciar", os.path.isfile(LNK), glob.glob(os.path.dirname(LNK) + r"\*"))
apps = lambda: ps("(Get-StartApps | ? Name -eq 'RenanDrop').AppID")
check("aparece em Todos os apps (Get-StartApps)", until(lambda: apps() != "", 60), apps())
check("aparece em Programas instalados", reg(UNINST, "DisplayName") == "RenanDrop", reg(UNINST, "DisplayName"))
print("     AppID:", apps(), "| versão:", version(), flush=True)

# 3. abrir pela própria entrada Run, como o Windows faz ao entrar
if INST.lower() not in procs():
    spawn(reg(RUN, "RenanDrop") or f'"{INST}" --hidden')
check("abre pela entrada Run", until(lambda: INST.lower() in procs() and listening()), procs())
check("menu de contexto aponta para o instalado", until(lambda: INST.lower() in (reg(MENU + r"\command", "") or "").lower(), 20), reg(MENU + r"\command", ""))

# 4. o portátil aberto de novo não toma o lugar
try:
    spawn([port_exe, "--hidden"]).wait(30)
except subprocess.TimeoutExpired:
    pass
time.sleep(3)
check("portátil aberto depois sai e a Run continua no instalado", port_exe.lower() not in procs() and INST.lower() in (reg(RUN, "RenanDrop") or "").lower(), procs())

# 5. atualização: primeiro adulterada (recusa), depois boa (aplica)
tmp = os.path.join(OUT, "release")
key = os.path.join(OUT, "teste.key")
pub = subprocess.run([CLI, "keygen", key], capture_output=True, text=True, check=True, creationflags=NOWIN).stdout.split()[-1]
pkg = glob.glob(os.path.join(B, "*-full.nupkg"))[0]
dst, url = release(tmp, pkg, key)
va = version()

with open(dst, "r+b") as f:
    f.seek(100)
    c = f.read(1)
    f.seek(100)
    f.write(bytes([c[0] ^ 1]))
restart(url)
control("update-install")
log = lambda: open(env["RENANDROP_LOG_FILE"], encoding="utf8", errors="replace").read()
check("pacote adulterado é recusado", until(lambda: "assinatura inv" in log(), 60))
time.sleep(5)
check("versão intacta depois da recusa", version() == va and not glob.glob(os.path.join(ROOT, "packages", f"*{VB}*")), version())

shutil.copy(pkg, dst)
restart(url)
control("update-install")
check(f"atualização assinada aplica ({va} -> {VB})", until(lambda: version() == VB, 90), version())
check("app reabre depois de atualizar", until(lambda: INST.lower() in procs() and listening(), 60), procs())
check("Run continua no instalado", INST.lower() in (reg(RUN, "RenanDrop") or "").lower(), reg(RUN, "RenanDrop"))

# 6. desinstalar, com o app aberto
un = reg(UNINST, "QuietUninstallString") or reg(UNINST, "UninstallString") or ""
print("     desinstalador:", un, flush=True)
subprocess.run(un, timeout=120, creationflags=NOWIN)
check("desinstalar encerra o app", until(lambda: INST.lower() not in procs(), 30), procs())
check("desinstalar tira a entrada Run", until(lambda: reg(RUN, "RenanDrop") is None, 30), reg(RUN, "RenanDrop"))
check("desinstalar tira o menu de contexto", until(lambda: reg(MENU) is None, 10))
check("desinstalar tira o atalho", until(lambda: not os.path.exists(LNK), 30))
check("desinstalar sai de Programas instalados", until(lambda: reg(UNINST) is None, 30))
check("desinstalar apaga o programa", until(lambda: not os.path.exists(INST), 30))
check("configurações e histórico ficam", os.path.isdir(os.path.join(ROAM, "RenanDrop")))

for f in glob.glob(os.path.join(LOCAL, "**", "[Vv]elopack*.log"), recursive=True)[:5]:
    shutil.copy(f, OUT)
os.remove(key)
shutil.rmtree(tmp, ignore_errors=True)
print("\n" + (f"{len(bad)} falha(s): " + "; ".join(bad) if bad else "tudo certo"))
sys.exit(1 if bad else 0)
