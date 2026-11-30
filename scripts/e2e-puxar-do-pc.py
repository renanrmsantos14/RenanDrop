"""E2E de "Puxar do PC": dois processos renandrop-cli (PC e Celular) em loopback, pasta FICTÍCIA em /tmp.

Uso: python3 scripts/e2e-puxar-do-pc.py target/debug/renandrop-cli  (imprime "RESULTADO: TUDO OK" ou falha com código 1)
"""
import atexit, json, os, subprocess, sys, threading, queue, time, hashlib, shutil, tempfile
if len(sys.argv) != 2: sys.exit("uso: python3 scripts/e2e-puxar-do-pc.py <caminho do renandrop-cli>")
CLI = sys.argv[1]
root = tempfile.mkdtemp(prefix="renandrop-e2e-")
procs = []
def _limpa():  # também em falha/tempo esgotado: sem processos presos nas portas nem lixo em /tmp
    for p in procs:
        if p.poll() is None: p.kill()
    shutil.rmtree(root, ignore_errors=True)
atexit.register(_limpa)
pasta = os.path.join(root, "PastaDeTeste")
os.makedirs(os.path.join(pasta, "Fotos"))
with open(os.path.join(pasta, "leia-me.txt"), "w") as f: f.write("arquivo de teste fictício\n")
with open(os.path.join(pasta, "Fotos", "praia.bin"), "wb") as f: f.write(os.urandom(20_000_000))
with open(os.path.join(root, "segredo.txt"), "w") as f: f.write("não pode sair\n")
os.symlink(os.path.join(root, "segredo.txt"), os.path.join(pasta, "atalho.txt"))

def log(who, msg): print(f"[{time.strftime('%H:%M:%S')}] {who:7} {msg}", flush=True)

class Node:
    def __init__(s, name, port):
        s.name = name
        s.p = subprocess.Popen([CLI, "serve", "--profile", os.path.join(root, name, "perfil"),
            "--port", str(port), "--name", name, "--recv", os.path.join(root, name, "recebidos"), "--no-discovery"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        procs.append(s.p)
        s.q = queue.Queue()
        threading.Thread(target=s._read, daemon=True).start()
        s.ready = s.wait("ready")
    def _read(s):
        for line in s.p.stdout:
            try: s.q.put(json.loads(line))
            except ValueError: pass
    def cmd(s, c):
        log(s.name, "> " + c); s.p.stdin.write(c + "\n"); s.p.stdin.flush()
    def wait(s, typ, pred=lambda e: True, t=60):
        end = time.time() + t
        while time.time() < end:
            try: e = s.q.get(timeout=max(0.01, end - time.time()))
            except queue.Empty: break
            if e.get("type") == typ and pred(e): return e
            if e.get("type") == "error" and typ != "error": return e
        raise SystemExit(f"{s.name}: tempo esgotado esperando {typ}")
    def ask(s, c, typ):
        s.cmd(c); e = s.wait(typ); log(s.name, "< " + json.dumps(e, ensure_ascii=False)[:220]); return e

pc, cel = Node("PC", 47811), Node("Celular", 47812)
pc_id, cel_id = pc.ready["id"], cel.ready["id"]
# Pareamento pelo código curto (os dois confirmam).
cel.cmd(f"pair 127.0.0.1:{pc.ready['port']}")
cp, pp = cel.wait("pair_prompt"), pc.wait("pair_prompt")
log("--", f"código mostrado nos dois lados: {cp['code']} / {pp['code']}")
cel.cmd("yes"); pc.cmd("yes"); cel.wait("pair_done"); pc.wait("pair_done")
pc.cmd(f"addr {cel_id} 127.0.0.1:{cel.ready['port']}"); cel.cmd(f"addr {pc_id} 127.0.0.1:{pc.ready['port']}")

ok = True
def expect(cond, what):
    global ok; ok &= bool(cond); log("CHECK", ("OK   " if cond else "FALHA") + " " + what)

e = cel.ask(f"roots {pc_id}", "roots"); expect(e["type"] == "error" and "acesso" in e["message"], "pareado sem 'Pode navegar' é recusado")
pc.ask(f"browse {cel_id} on", "browse")
e = cel.ask(f"roots {pc_id}", "roots"); expect(e.get("roots") == [], "nada liberado por padrão")
d = pc.ask(f"share {pasta}", "shared"); rid = d["id"]
e = cel.ask(f"roots {pc_id}", "roots"); expect([r["name"] for r in e["roots"]] == ["PastaDeTeste"], "só a pasta liberada aparece")
e = cel.ask(f"ls {pc_id} {rid}", "listing"); names = [x["name"] for x in e["entries"]]
expect(names == ["Fotos", "leia-me.txt"], f"listagem sem o atalho que escapa: {names}")
e = cel.ask(f"ls {pc_id} {rid} Fotos", "listing"); expect([x["name"] for x in e["entries"]] == ["praia.bin"], "subpasta")
e = cel.ask(f"pull {pc_id} {rid} Fotos/praia.bin", "pulled"); expect(e.get("bytes") == 20_000_000, "baixou 20 MB")
h = lambda p: hashlib.sha256(open(p, "rb").read()).hexdigest()
got = os.path.join(root, "Celular", "recebidos", "praia.bin")
expect(os.path.exists(got) and h(got) == h(os.path.join(pasta, "Fotos", "praia.bin")), "SHA-256 igual ao original")
t = pc.wait("transfer", lambda e: e.get("finished")); log("PC", f"< histórico: {t['dir']} {t['state']} '{t['summary']}'")
expect(t["dir"] == "send" and t["state"] == "done", "PC registra o download como envio concluído")
for bad in ["../segredo.txt", "Fotos/../../segredo.txt", "/etc/passwd", "atalho.txt", "Fotos"]:
    e = cel.ask(f"pull {pc_id} {rid} {bad}", "pulled"); expect(e["type"] == "error", f"recusado: {bad}")
expect(not os.path.exists(os.path.join(root, "Celular", "recebidos", "segredo.txt")), "segredo nunca chegou ao celular")
pc.cmd(f"unshare {rid}"); time.sleep(0.3)
e = cel.ask(f"ls {pc_id} {rid}", "listing"); expect(e["type"] == "error", "pasta revogada não abre mais")
d = pc.ask(f"share {pasta}", "shared"); pc.ask(f"browse {cel_id} off", "browse")
e = cel.ask(f"ls {pc_id} {d['id']}", "listing"); expect(e["type"] == "error", "aparelho revogado não navega mais")
pc.cmd("quit"); cel.cmd("quit"); time.sleep(0.5)
log("--", "RESULTADO: " + ("TUDO OK" if ok else "HOUVE FALHA"))
sys.exit(0 if ok else 1)
