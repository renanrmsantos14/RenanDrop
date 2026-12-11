"""Peças comuns dos testes ponta a ponta da área de transferência (Linux e Windows)."""
import atexit, json, os, queue, shutil, socket, subprocess, sys, tempfile, threading, time

procs = []
results = {}
root = tempfile.mkdtemp(prefix="rd-clip-e2e-")
OUT = "."


def init(out):
    global OUT
    OUT = os.path.abspath(out)
    os.makedirs(OUT, exist_ok=True)
    atexit.register(cleanup)


def log(who, msg):
    print(f"[{time.strftime('%H:%M:%S')}] {who:10} {msg}", flush=True)


def cleanup():  # só por handle do que este script abriu
    for p in procs:
        if p.poll() is None:
            p.kill()
    shutil.rmtree(root, ignore_errors=True)


def check(name, cond, detail=""):
    results[name] = {"ok": bool(cond), "detalhe": str(detail)[:300]}
    log("CHECK", ("OK    " if cond else "FALHA ") + name + (f"  [{str(detail)[:200]}]" if detail else ""))
    return bool(cond)


def finish():
    json.dump(results, open(os.path.join(OUT, "resultado.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=1)
    bad = [k for k, v in results.items() if not v["ok"]]
    log("--", f"{len(results) - len(bad)}/{len(results)} verificações ok" + (f"; falhas: {bad}" if bad else ""))
    sys.exit(1 if bad else 0)


def until(fn, t=30, step=0.5):
    """Repete fn até devolver algo verdadeiro; devolve esse valor (ou None no prazo)."""
    end = time.time() + t
    while time.time() < end:
        try:
            v = fn()
        except Exception:
            v = None
        if v:
            return v
        time.sleep(step)
    return None


class Cli:
    """renandrop-cli serve (JSON por linha). Aceita linhas que não são objeto (ex.: `peers`)."""

    def __init__(s, exe, name, port, profile, recv, clip=False):
        args = [exe, "serve", "--profile", profile, "--port", str(port), "--name", name, "--recv", recv]
        # Com a área aberta precisa da descoberta: é ela que repõe os endereços gravados por `remote`.
        args.append("--clip" if clip else "--no-discovery")
        s.name = name
        s.p = subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1,
                               **({"creationflags": 0x08000000} if os.name == "nt" else {}))
        procs.append(s.p)
        s.q = queue.Queue()
        s.log = open(os.path.join(OUT, f"cli-{name.replace(' ', '_')}.log"), "w", encoding="utf-8")
        threading.Thread(target=s._read, daemon=True).start()
        s.ready = s.wait("ready")

    def _read(s):
        for line in s.p.stdout:
            s.log.write(line)
            s.log.flush()
            try:
                s.q.put(json.loads(line))
            except ValueError:
                pass

    def cmd(s, c):
        log(s.name, "> " + (c if len(c) < 120 else c[:120] + "..."))
        s.p.stdin.write(c + "\n")
        s.p.stdin.flush()

    def wait(s, typ, pred=lambda e: True, t=60):
        end = time.time() + t
        while time.time() < end:
            try:
                e = s.q.get(timeout=max(0.01, end - time.time()))
            except queue.Empty:
                break
            if isinstance(e, dict) and e.get("type") == typ and pred(e):
                return e
        raise SystemExit(f"{s.name}: tempo esgotado esperando {typ}")

    def quit(s):
        try:
            s.cmd("quit")
            s.p.wait(timeout=15)
        except Exception:
            s.p.kill()


def pair(a, b, remote=True):
    """Pareia dois CLIs (sem --clip, para a lista de aparelhos nascer completa na 1ª abertura)."""
    b.cmd(f"pair 127.0.0.1:{a.ready['port']}")
    b.wait("pair_prompt")
    a.wait("pair_prompt")
    b.cmd("yes")
    a.cmd("yes")
    b.wait("pair_done")
    a.wait("pair_done")
    if remote:  # grava no config.json de cada perfil; sem mDNS os apps se acham por aqui
        a.cmd(f"remote 127.0.0.1:{b.ready['port']}")
        b.cmd(f"remote 127.0.0.1:{a.ready['port']}")
        time.sleep(1.5)


def ctrl(port, token, cmd):
    """Fala com o canal de controle do app (`clip-status`, `clip-items`, `clip-pause-on`...)."""
    with socket.create_connection(("127.0.0.1", port), timeout=5) as s:
        s.settimeout(10)
        s.sendall((json.dumps({"token": token, "paths": [], "cmd": cmd}) + "\n").encode())
        data = b""
        while not data.endswith(b"\n"):
            chunk = s.recv(65536)
            if not chunk:
                break
            data += chunk
    return json.loads(data.decode())


class App:
    def __init__(s, exe, name, profile, port, ctrl_port, recv, env=None, logname=None, extra=()):
        s.name, s.profile, s.ctrl_port = name, profile, ctrl_port
        s.log_path = os.path.join(OUT, logname or f"app-{name.replace(' ', '_')}.log")
        e = dict(os.environ, RENANDROP_LOG_FILE=s.log_path, **(env or {}))
        args = [exe, "--profile", profile, "--port", str(port), "--ctrl-port", str(ctrl_port), "--name", name,
                "--recv", recv, "--no-integration", "--hidden", "--no-edge", *extra]
        s.p = subprocess.Popen(args, env=e, **({"creationflags": 0x08000000} if os.name == "nt" else {}))
        procs.append(s.p)
        log(name, f"app pid {s.p.pid}")

    def token(s):
        return open(os.path.join(s.profile, "control.token"), encoding="utf-8").read().strip()

    def c(s, cmd):
        return ctrl(s.ctrl_port, s.token(), cmd)

    def status(s):
        return s.c("clip-status")

    def items(s):
        return s.c("clip-items")["items"]

    def logtext(s):
        try:
            return open(s.log_path, encoding="utf-8", errors="replace").read()
        except OSError:
            return ""

    def stop(s):
        if s.p.poll() is None:
            s.p.kill()
            s.p.wait()
