"""E2E da gaveta da borda no Windows: arraste OLE real (win_drag.exe) -> gaveta -> envio -> SHA-256.

Uso (no runner windows-latest, sessão de desktop interativa):
  python scripts/e2e-gaveta-windows.py <pasta com renandrop.exe, renandrop-cli.exe, win_drag.exe> <pasta de saída>

Origem: `renandrop.exe --hidden` (perfil A, com a gaveta). Receptor: `renandrop-cli serve` (perfil B,
"Celular do Renan", sem aceite automático para provar o estado "Confirme no ..."). O pareamento é feito
antes pelos dois CLIs, como em e2e-puxar-do-pc.py; o perfil A depois é aberto pelo app, que enxerga o
receptor por `remote 127.0.0.1:porta` (sem mDNS). Saída: prints (PNG), logs e resultado.json na pasta de saída.
Termina com código 0 só se todos os cenários passarem.
"""
import atexit, hashlib, json, os, queue, re, shutil, subprocess, sys, tempfile, threading, time

if len(sys.argv) != 3:
    sys.exit("uso: python scripts/e2e-gaveta-windows.py <pasta dos .exe> <pasta de saída>")
BIN, OUT = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2])
APP, CLI, DRAG = (os.path.join(BIN, n) for n in ("renandrop.exe", "renandrop-cli.exe", "win_drag.exe"))
SIZE_MB = int(os.environ.get("E2E_SIZE_MB", "200"))
os.makedirs(OUT, exist_ok=True)
root = tempfile.mkdtemp(prefix="rd-e2e-")
procs = []
results = {}
mem = {}


def log(who, msg):
    print(f"[{time.strftime('%H:%M:%S')}] {who:8} {msg}", flush=True)


def cleanup():  # só por handle/PID do que este script abriu
    for p in procs:
        if p.poll() is None:
            p.kill()
    shutil.rmtree(root, ignore_errors=True)


atexit.register(cleanup)


class Cli:
    """renandrop-cli serve com JSON por linha (mesmo protocolo do e2e-puxar-do-pc.py)."""

    def __init__(s, name, port, profile, recv):
        s.name = name
        s.p = subprocess.Popen([CLI, "serve", "--profile", profile, "--port", str(port), "--name", name,
                                "--recv", recv, "--no-discovery"],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        procs.append(s.p)
        s.q, s.log = queue.Queue(), open(os.path.join(OUT, f"cli-{name.replace(' ', '_')}.log"), "w", encoding="utf-8")
        threading.Thread(target=s._read, daemon=True).start()
        s.ready = s.wait("ready")

    def _read(s):
        for line in s.p.stdout:
            s.log.write(line); s.log.flush()
            try:
                s.q.put(json.loads(line))
            except ValueError:
                pass

    def cmd(s, c):
        log(s.name, "> " + c)
        s.p.stdin.write(c + "\n"); s.p.stdin.flush()

    def wait(s, typ, pred=lambda e: True, t=60):
        end = time.time() + t
        while time.time() < end:
            try:
                e = s.q.get(timeout=max(0.01, end - time.time()))
            except queue.Empty:
                break
            if e.get("type") == typ and pred(e):
                return e
            if e.get("type") == "error" and typ != "error":
                raise SystemExit(f"{s.name}: erro do CLI: {e}")
        raise SystemExit(f"{s.name}: tempo esgotado esperando {typ}")

    def drain(s):
        out = []
        while True:
            try:
                out.append(s.q.get_nowait())
            except queue.Empty:
                return out


class Shots:
    """PowerShell residente: CopyFromScreen com CAPTUREBLT (sem ele janelas em camadas, como a gaveta, saem em branco)."""
    PS = r'''
Add-Type -ReferencedAssemblies System.Drawing -TypeDefinition @"
using System; using System.Drawing; using System.Drawing.Imaging; using System.Runtime.InteropServices;
public class Cap {
  [DllImport("user32.dll")] static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] static extern IntPtr GetDC(IntPtr h);
  [DllImport("user32.dll")] static extern int ReleaseDC(IntPtr h, IntPtr dc);
  [DllImport("user32.dll")] static extern int GetSystemMetrics(int i);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleDC(IntPtr dc);
  [DllImport("gdi32.dll")] static extern IntPtr CreateCompatibleBitmap(IntPtr dc, int w, int h);
  [DllImport("gdi32.dll")] static extern IntPtr SelectObject(IntPtr dc, IntPtr o);
  [DllImport("gdi32.dll")] static extern bool BitBlt(IntPtr d, int x, int y, int w, int h, IntPtr s, int sx, int sy, int rop);
  [DllImport("gdi32.dll")] static extern bool DeleteObject(IntPtr o);
  [DllImport("gdi32.dll")] static extern bool DeleteDC(IntPtr dc);
  public static void Init() { SetProcessDPIAware(); }
  // SRCCOPY | CAPTUREBLT: sem CAPTUREBLT janelas em camadas (a gaveta) saem em branco.
  public static void Save(string path) {
    int w = GetSystemMetrics(0), h = GetSystemMetrics(1);
    IntPtr dc = GetDC(IntPtr.Zero), mem = CreateCompatibleDC(dc), bmp = CreateCompatibleBitmap(dc, w, h);
    IntPtr old = SelectObject(mem, bmp);
    BitBlt(mem, 0, 0, w, h, dc, 0, 0, 0x40CC0020);
    SelectObject(mem, old);
    using (Image img = Image.FromHbitmap(bmp)) { img.Save(path, ImageFormat.Png); }
    DeleteObject(bmp); DeleteDC(mem); ReleaseDC(IntPtr.Zero, dc);
  }
}
"@
[Cap]::Init()
while (($l = [Console]::In.ReadLine()) -ne $null) {
  try { [Cap]::Save($l); [Console]::Out.WriteLine("ok") } catch { [Console]::Out.WriteLine("erro: " + $_.Exception.Message) }
}
'''

    def __init__(s):
        path = os.path.join(root, "shots.ps1")
        open(path, "w", encoding="utf-8").write(s.PS)
        s.p = subprocess.Popen(["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path],
                               stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1)
        procs.append(s.p)
        s.n = 0

    def shot(s, name):
        f = os.path.join(OUT, name + ".png")
        t0 = time.time()
        s.p.stdin.write(f + "\n"); s.p.stdin.flush()
        # readline() sem prazo prenderia o job por 45 min se o PowerShell travasse.
        q = queue.Queue()
        threading.Thread(target=lambda: q.put(s.p.stdout.readline()), daemon=True).start()
        try:
            r = q.get(timeout=15).strip()
        except queue.Empty:
            sys.exit(f"FALHA: o PowerShell não respondeu ao print {name} em 15 s")
        log("print", f"{name}.png ({r or 'sem resposta'}, {time.time() - t0:.2f}s)")
        return f


def sha(p):
    h = hashlib.sha256()
    with open(p, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def ps_json(cmd):
    r = subprocess.run(["powershell.exe", "-NoProfile", "-Command", cmd], capture_output=True, text=True)
    if not r.stdout.strip():
        return []
    try:
        return json.loads(r.stdout)
    except ValueError:
        return {"erro": (r.stdout + r.stderr)[:300]}


def memory(pid):
    own = ps_json(f"Get-Process -Id {pid} | Select-Object @{{n='ws_mb';e={{[math]::Round($_.WorkingSet64/1MB,1)}}}},"
                  f"@{{n='private_mb';e={{[math]::Round($_.PrivateMemorySize64/1MB,1)}}}} | ConvertTo-Json -Compress")
    kids = ps_json(f"@(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | ForEach-Object {{ $p = Get-Process -Id $_.ProcessId -ErrorAction SilentlyContinue; "
                   "if ($p) { [pscustomobject]@{name=$p.ProcessName; ws_mb=[math]::Round($p.WorkingSet64/1MB,1); private_mb=[math]::Round($p.PrivateMemorySize64/1MB,1)} } }) | ConvertTo-Json -Compress")
    return {"processo": own, "filhos": kids or []}


def run_drag(shots, src, alvo, prefix):
    """Roda win_drag.exe; tira print a cada STAGE. Devolve (DROPEFFECT, linhas)."""
    p = subprocess.Popen([DRAG, src, alvo], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    procs.append(p)
    lines, effect = [], None
    names = {"faixa": f"{prefix}1-faixa", "gaveta": f"{prefix}2-gaveta", "alvo": f"{prefix}2b-alvo"}
    for line in p.stdout:
        line = line.strip()
        log("win_drag", line)
        lines.append(line)
        if line.startswith("STAGE "):
            shots.shot(names.get(line.split()[1], f"{prefix}{line.split()[1]}"))
        if line.startswith("DROPEFFECT "):
            effect = int(line.split()[1])
    p.wait()
    return effect, lines


def check(name, cond, detail=""):
    results[name] = {"ok": bool(cond), "detalhe": detail}
    log("CHECK", ("OK    " if cond else "FALHA ") + name + (f"  [{detail}]" if detail else ""))


def main():
    for n in (APP, CLI, DRAG):
        if not os.path.exists(n):
            sys.exit(f"não achei {n}")
    src_dir = os.path.join(root, "origem-arquivos")
    os.makedirs(src_dir)
    src = os.path.join(src_dir, "video-de-teste.bin")
    with open(src, "wb") as f:
        for _ in range(SIZE_MB):
            f.write(os.urandom(1 << 20))
    want = sha(src)
    log("--", f"arquivo de teste: {SIZE_MB} MB, sha256 {want[:16]}...")

    pa, pb = os.path.join(root, "perfilA"), os.path.join(root, "perfilB")
    recv_a, recv_b = os.path.join(root, "recvA"), os.path.join(root, "recvB")
    os.makedirs(pb)
    # Receptor pede confirmação: prova o estado "Confirme no ...".
    json.dump({"auto_accept": False}, open(os.path.join(pb, "config.json"), "w"))

    # 1) Pareamento pelos CLIs (perfil A como "PC Casa", perfil B como "Celular do Renan").
    a = Cli("PC Casa", 47821, pa, recv_a)
    b = Cli("Celular do Renan", 47822, pb, recv_b)
    b.cmd(f"pair 127.0.0.1:{a.ready['port']}")
    pb_, pa_ = b.wait("pair_prompt"), a.wait("pair_prompt")
    log("--", f"código nos dois lados: {pb_['code']} / {pa_['code']}")
    b.cmd("yes"); a.cmd("yes")
    b.wait("pair_done"); a.wait("pair_done")
    a.cmd(f"remote 127.0.0.1:{b.ready['port']}")  # grava em config.json do perfil A; o app sonda sozinho
    time.sleep(1)  # config.json gravado
    a.cmd("quit"); a.p.wait(timeout=15)
    b.drain()

    # 2) Origem: o app com a gaveta, no mesmo perfil A.
    app_log = os.path.join(OUT, "origem-app.log")
    env = dict(os.environ, RENANDROP_LOG_FILE=app_log)
    app = subprocess.Popen([APP, "--profile", pa, "--port", "47821", "--ctrl-port", "47819", "--name", "PC Casa",
                            "--recv", recv_a, "--no-integration", "--hidden"], env=env)
    procs.append(app)
    log("origem", f"renandrop.exe pid {app.pid}")
    end = time.time() + 40
    while time.time() < end and not (os.path.exists(app_log) and "pronta (Windows)" in open(app_log, encoding="utf-8").read()):
        if app.poll() is not None:
            raise SystemExit(f"origem saiu com código {app.returncode}")
        time.sleep(0.5)
    check("gaveta iniciou (log 'pronta')", os.path.exists(app_log) and "pronta (Windows)" in open(app_log, encoding="utf-8").read())
    time.sleep(12)  # primeira sondagem do receptor + tudo assentar antes de medir

    # 6) Memória parado.
    mem.update(memory(app.pid))
    log("memória", json.dumps(mem))
    check("memória medida", "ws_mb" in mem.get("processo", {}), json.dumps(mem))

    shots = Shots()
    time.sleep(1)
    shots.shot("0-repouso")

    # 3) Soltar fora de um cartão: nada enviado.
    b.drain()
    eff, _ = run_drag(shots, src, "fora", "fora-")
    time.sleep(4)
    got = [e for e in b.drain() if e.get("type") in ("offer", "transfer")]
    arquivos = [os.path.join(d, f) for d, _, fs in os.walk(recv_b) for f in fs] if os.path.isdir(recv_b) else []
    check("cenário 3: fora do cartão -> DROPEFFECT_NONE", eff == 0, f"efeito={eff}")
    check("cenário 3: nada chegou ao receptor", not got and not arquivos, f"eventos={len(got)} arquivos={len(arquivos)}")
    log_txt = open(app_log, encoding="utf-8").read()
    # Fora de um cartão o DragOver responde NONE e o OLE nem chama Drop: não pode haver "drop" no log.
    check("cenário 3: gaveta viu o arraste e nenhum drop foi despachado", "drag enter com 1 arquivos" in log_txt and "gaveta da borda: drop com" not in log_txt)
    time.sleep(2)

    # 1 + 2) Soltar no cartão.
    b.drain()
    eff, _ = run_drag_async(shots, b, src, app_log)
    log_txt = open(app_log, encoding="utf-8").read()
    check("cenário 1: faixa mostrada (log)", "faixa mostrada" in log_txt)
    check("cenário 1: drag enter com 1 arquivo (log)", "drag enter com 1 arquivos" in log_txt)
    check("cenário 2: DROPEFFECT_COPY no cartão", eff == 1, f"efeito={eff}")
    check("cenário 2: drop no cartão do receptor (log)", "drop com 1 arquivos em Celular do Renan" in log_txt)

    rec = [os.path.join(d, f) for d, _, fs in os.walk(recv_b) for f in fs] if os.path.isdir(recv_b) else []
    got_path = next((p for p in rec if os.path.basename(p) == os.path.basename(src)), None)
    check("cenário 2: arquivo chegou com SHA-256 igual", got_path is not None and sha(got_path) == want,
          f"{got_path} {os.path.getsize(got_path) if got_path else ''}")

    # Tempos (QPC) dos dois arrastes: gatilho do gancho -> faixa na tela e DragEnter -> primeiro
    # quadro do painel. Meta de um quadro a 60 Hz. Build debug, num runner sem placa de vídeo.
    log_txt = open(app_log, encoding="utf-8").read()
    tempos = {k: [float(v) for v in re.findall(rf"edge-timing {k}=([\d.]+)", log_txt)] for k in ("faixa_ms", "gaveta_ms")}
    log("tempos", json.dumps(tempos))
    for k, v in tempos.items():
        check(f"tempo {k} <= 16 ms", bool(v) and max(v) <= 16.0, f"{v}")
    fundo = "acrílico" if "fundo acrílico do sistema" in log_txt else ("sólido" if "fundo sólido" in log_txt else "?")
    fontes = next((l.split("gaveta da borda: fontes ", 1)[1] for l in log_txt.splitlines() if "gaveta da borda: fontes " in l), "?")
    log("visual", f"fundo {fundo}; fontes {fontes}")

    json.dump({"resultados": results, "memoria": mem, "arquivo_mb": SIZE_MB, "tempos": tempos, "fundo": fundo, "fontes": fontes},
              open(os.path.join(OUT, "resultado.json"), "w", encoding="utf-8"), ensure_ascii=False, indent=2)
    ok = all(r["ok"] for r in results.values())
    log("--", "RESULTADO: " + ("TUDO OK" if ok else "HOUVE FALHA"))
    return 0 if ok else 1


def run_drag_async(shots, recv, src, app_log):
    """Arraste até o cartão; enquanto o receptor não aceitar, tira os prints de confirmação/progresso/entregue."""
    last_prog = 0.0
    p = subprocess.Popen([DRAG, src, "cartao"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
    procs.append(p)
    out, effect = queue.Queue(), None
    threading.Thread(target=lambda: [out.put(l.strip()) for l in p.stdout], daemon=True).start()
    names = {"faixa": "1-faixa", "gaveta": "2-gaveta", "alvo": "2b-alvo"}
    offered = False
    finished = None
    progress = 0
    effect_at = 0
    end = time.time() + 150
    while time.time() < end and finished is None:
        try:
            line = out.get(timeout=0.05)
            log("win_drag", line)
            if line.startswith("STAGE "):
                shots.shot(names.get(line.split()[1], line.split()[1]))
            if line.startswith("DROPEFFECT "):
                effect = int(line.split()[1])
                effect_at = time.time()
        except queue.Empty:
            pass
        if effect is not None and not offered and time.time() - effect_at > 20:
            break  # soltou e nada chegou ao receptor
        if p.poll() is not None and effect is None and out.empty():
            break  # o ajudante morreu sem resultado
        for e in recv.drain():
            if e.get("type") == "offer" and not offered:
                offered = True
                time.sleep(0.8)  # o cartão troca para "Confirme no ..." logo após o envio
                shots.shot("3-confirme")
                recv.cmd("accept")
            elif e.get("type") == "transfer":
                if e.get("finished"):
                    finished = e
                    log("receptor", f"transferência final: {e.get('state')} {e.get('summary')}")
        if offered and finished is None and time.time() - last_prog > 1.5:
            last_prog = time.time()
            progress += 1
            shots.shot(f"4-progresso-{progress:02d}")
    if finished is not None:
        # O emissor sabe do fim depois do receptor: o print espera a gaveta desenhar "Entregue".
        end = time.time() + 10
        while time.time() < end and "envio terminou" not in open(app_log, encoding="utf-8").read():
            time.sleep(0.2)
        time.sleep(0.3)
        shots.shot("5-entregue")
        knew = "envio terminou (done)" in open(app_log, encoding="utf-8").read()
        late = ""
        if not knew:
            # Diagnóstico: mede quanto a gaveta demora além do limite, sem afrouxar o check.
            t0, end = time.time(), time.time() + 200
            while time.time() < end and "envio terminou" not in open(app_log, encoding="utf-8").read():
                time.sleep(0.5)
            said = "envio terminou" in open(app_log, encoding="utf-8").read()
            late = f"soube {10 + time.time() - t0:.0f} s depois do receptor" if said else "não soube em 210 s"
            shots.shot("5b-atrasado")
        check("cenário 2: gaveta soube do fim do envio (log)", knew, late)
    check("cenário 2: 'Confirme no ...' (offer chegou ao receptor)", offered)
    check("cenário 2: receptor concluiu (done)", bool(finished) and finished.get("state") == "done", json.dumps(finished)[:200] if finished else "sem fim")
    if p.poll() is None:
        p.kill()
    return effect, None


if __name__ == "__main__":
    try:
        code = main()
    except BaseException as e:  # inclui SystemExit com mensagem: grava o que deu e falha
        code = e.code if isinstance(e, SystemExit) and isinstance(e.code, int) else 1
        if not (isinstance(e, SystemExit) and isinstance(e.code, int)):
            log("ERRO", repr(e))
        json.dump({"resultados": results, "memoria": mem, "erro": repr(e)}, open(os.path.join(OUT, "resultado.json"), "w", encoding="utf-8"),
                  ensure_ascii=False, indent=2)
    sys.exit(code)
