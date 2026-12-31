#!/usr/bin/env python3
"""실제 앱의 호출 지연과 대기 메모리를 잰다.
단축키 ⌥R을 시스템에 게시한 시각부터 앱이 첫 프레임을 그린 시각까지가 호출 지연이다.
사용: measure.py <반복> <폴더>...   (먼저 run.sh로 도구와 앱을 빌드해 둔다)
측정 중 팝업이 반복해서 뜬다. 키보드를 쓰지 않는다.
"""
import os, re, subprocess, sys, time
here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "../../.."))
n, folders = int(sys.argv[1]), sys.argv[2:]
keys = os.path.join(here, "build/keys")
env = {**os.environ, "RECENTIFY_FOLDERS": ":".join(folders), "RECENTIFY_TRACE": "1"}
p = subprocess.Popen([os.path.join(root, "target/release/recentify")], stderr=subprocess.PIPE, text=True, bufsize=1, env=env)
p.stderr.readline()  # 준비 메시지

def footprint():
    out = subprocess.run(["vmmap", "--summary", str(p.pid)], capture_output=True, text=True).stdout
    m = re.search(r"Physical footprint:\s+([\d.]+)([KMG])", out)
    return float(m.group(1)) * {"K": 1 / 1024, "M": 1, "G": 1024}[m.group(2)]

def cputime():
    t = subprocess.run(["ps", "-o", "cputime=", "-p", str(p.pid)], capture_output=True, text=True).stdout.strip()
    mm, ss = t.split(":")
    return int(mm) * 60 + float(ss)

stages = []
def cycle():
    post = int(re.search(r"post_ns=(\d+)", subprocess.run([keys, "hotkey"], capture_output=True, text=True).stdout).group(1))
    while True:  # macOS가 같은 stderr에 찍는 시스템 로그 줄은 건너뛴다
        m = re.search(r"frame_ns=(\d+)", p.stderr.readline())
        if m:
            break
    frame = int(m.group(1))
    d = dict(re.findall(r"(\w+)=([\d.]+)", m.string))
    stages.append([(int(d["enter_ns"]) - post) / 1e6] + [float(d[k]) for k in ("scan_ms", "build_ms", "show_ms", "draw_ms")])
    time.sleep(0.12)
    subprocess.run([keys, "pid", str(p.pid), "esc"])
    time.sleep(0.12)
    return (frame - post) / 1e6

import atexit
atexit.register(lambda: p.poll() is None and p.kill())   # 실패해도 단축키를 잡은 프로세스가 남지 않게 한다
time.sleep(1.5)
launch = footprint()
lat = [cycle()]
time.sleep(10)
one = footprint()
c0 = cputime(); t0 = time.time()
idle_secs = float(os.environ.get("RECENTIFY_IDLE_SECS", "30"))
time.sleep(idle_secs)
idle_cpu = cputime() - c0
lat += [cycle() for _ in range(n - 1)]
time.sleep(10)
many = footprint()
p.terminate()
p.wait()
s = sorted(lat[1:])
p95 = s[-(-len(s) * 95 // 100) - 1]
print(f"first={lat[0]:.1f}ms  repeat: median={s[len(s)//2]:.1f}ms p95={p95:.1f}ms max={s[-1]:.1f}ms n={len(s)}")
print(f"footprint: launch={launch:.1f}MB after-1={one:.1f}MB after-{n}={many:.1f}MB delta={many-one:+.1f}MB")
print(f"idle cpu over {idle_secs:.0f}s = {idle_cpu:.2f}s")
med = lambda i: sorted(r[i] for r in stages[1:])[len(stages[1:]) // 2]
print("stage medians (repeat): " + "  ".join(f"{name}={med(i):.1f}ms" for i, name in enumerate(["key→handler", "scan+index", "build UI", "order front", "first draw"])))
