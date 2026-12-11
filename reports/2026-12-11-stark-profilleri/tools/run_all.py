# SPDX-License-Identifier: MIT OR Apache-2.0
# Measurement only (B6): runs the measurements and writes results/run-<kind>.json. Not product code.
# B=<copy of the report folder> python3 -I run_all.py [--only ballot|wasm|aggregate|extra]
import hashlib, json, os, platform, re, subprocess, sys, time

B = os.environ["B"]
BIN = f"{B}/bin"
OUT = f"{B}/results"
os.makedirs(OUT, exist_ok=True)
RUSTFLAGS = {"native": "-C target-cpu=native", "avx2": "-C target-cpu=x86-64-v3", "generic": "-C target-cpu=x86-64"}
WASMFLAGS = {"simd": '--cfg getrandom_backend="custom" -C target-feature=+simd128',
             "nosimd": '--cfg getrandom_backend="custom"'}
PROFILES = ["mevcut", "standart-128", "yuksek"]


def timed(cmd, tag):
    tfile = f"{OUT}/{tag}.time"
    t0 = time.time()
    p = subprocess.run(["/usr/bin/time", "-v", "-o", tfile] + cmd, capture_output=True, text=True)
    wall = time.time() - t0
    if p.returncode != 0:
        r = {"tag": tag, "error": p.stderr[-1500:], "exit": p.returncode, "process_wall_s": round(wall, 2),
             "command": " ".join(cmd)}
        with open(f"{OUT}/{tag}.json", "w") as f:
            json.dump(r, f, indent=1)
        print(json.dumps({"tag": tag, "error_tail": p.stderr[-300:]}), flush=True)
        return r
    tv = open(tfile).read()
    rss = int(re.search(r"Maximum resident set size \(kbytes\): (\d+)", tv).group(1))
    line = [l for l in p.stdout.splitlines() if l.startswith("{")][-1]
    r = json.loads(line)
    r.update({"tag": tag, "process_max_rss_kb": rss, "process_wall_s": round(wall, 2), "command": " ".join(cmd)})
    with open(f"{OUT}/{tag}.json", "w") as f:
        json.dump(r, f, indent=1)
    print(json.dumps({k: r[k] for k in r if k not in ("command",)}), flush=True)
    return r


def cpu_info():
    text = open("/proc/cpuinfo").read()
    model = re.search(r"model name\s*: (.*)", text).group(1)
    flags = re.search(r"flags\s*: (.*)", text).group(1).split()
    return {"model": model, "logical_cpus": os.cpu_count(),
            "flags_simd": sorted(f for f in flags if f.startswith(("avx", "sse4", "fma", "bmi"))),
            "mem_total_kb": int(re.search(r"MemTotal:\s*(\d+)", open("/proc/meminfo").read()).group(1))}


def main():
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    results = []
    if only in (None, "ballot"):
        for cpu, profs in (("native", PROFILES), ("avx2", ["mevcut"])):
            for prof in profs:
                for depth in (3, 10):
                    r = timed([f"{BIN}/{cpu}-{prof}-b6_ballot", str(depth), "5"], f"ballot-{cpu}-{prof}-d{depth}")
                    r.update({"cpu_target": cpu, "rustflags": RUSTFLAGS[cpu], "profile": prof})
                    results.append(r)
    if only in (None, "wasm"):
        for simd in ("simd", "nosimd"):
            for prof in PROFILES:
                r = timed(["node", f"{B}/tools/wasmbench/run.mjs", f"{BIN}/wasm-{simd}-{prof}.wasm", "10", "5"],
                          f"wasm-{simd}-{prof}-d10")
                r.update({"cpu_target": "wasm32", "rustflags": WASMFLAGS[simd], "profile": prof, "simd128": simd == "simd"})
                results.append(r)
    if only in (None, "aggregate"):
        for cpu, profs in (("native", ["mevcut", "standart-128"]), ("avx2", ["mevcut"])):
            for prof in profs:
                exe = f"{BIN}/{cpu}-{prof}-b6_aggregate"
                if not os.path.exists(exe):
                    continue
                r = timed([exe], f"aggregate-{cpu}-{prof}")
                r.update({"cpu_target": cpu, "rustflags": RUSTFLAGS[cpu], "profile": prof})
                results.append(r)
    if only == "extra":
        for depth in (3, 10):
            r = timed([f"{BIN}/generic-mevcut-b6_ballot", str(depth), "5"], f"ballot-generic-mevcut-d{depth}")
            r.update({"cpu_target": "generic", "rustflags": RUSTFLAGS["generic"], "profile": "mevcut"})
            results.append(r)
        r = timed([f"{BIN}/generic-mevcut-b6_aggregate"], "aggregate-generic-mevcut")
        r.update({"cpu_target": "generic", "rustflags": RUSTFLAGS["generic"], "profile": "mevcut"})
        results.append(r)
        for simd in ("simd", "nosimd"):
            for prof in PROFILES:
                r = timed(["node", f"{B}/tools/wasmbench/run.mjs", f"{BIN}/wasm-{simd}-{prof}.wasm", "10", "10"],
                          f"wasm10-{simd}-{prof}-d10")
                r.update({"cpu_target": "wasm32", "rustflags": WASMFLAGS[simd], "profile": prof, "simd128": simd == "simd"})
                results.append(r)
    patch = open(f"{B}/b6.patch", "rb").read()
    run = {"date": time.strftime("%Y-%m-%d"), "machine": cpu_info(), "kernel": platform.release(),
           "rustc": subprocess.run(["rustc", "--version"], capture_output=True, text=True, cwd=f"{B}/src").stdout.strip(),
           "node": subprocess.run(["node", "--version"], capture_output=True, text=True).stdout.strip(),
           "source": {"repo": "plonky3-test-with-wasm", "commit": "90ee868", "patch_sha256": hashlib.sha256(patch).hexdigest(),
                      "d5_patch_sha256": hashlib.sha256(open(f"{B}/b6-d5.patch", "rb").read()).hexdigest()},
           "results": results}
    name = f"{OUT}/run-{only or 'all'}.json"
    with open(name, "w") as f:
        json.dump(run, f, indent=1)
    print("wrote", name)


main()
