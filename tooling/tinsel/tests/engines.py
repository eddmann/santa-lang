"""Exercise both Tinsel commands via the production CLI entry points."""
import json
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[3]


def check_lookup(binary, work):
    # A relocated launcher must work without its evaluator or build directory.
    with tempfile.TemporaryDirectory(dir=work) as folder:
        here = Path(folder)
        path = here / "on-path"
        path.mkdir()
        exe = here / "santa"
        shutil.copy2(binary, exe)
        # The Olive and Donner launchers use dirname before entering either tool.
        (path / "dirname").symlink_to(shutil.which("dirname"))
        env = dict(os.environ, PATH=str(path))

        def dispatch(command, status, expected=""):
            proc = subprocess.run(
                [exe, command, "--", "two words"], cwd=work, env=env, input="stdin",
                text=True, capture_output=True, timeout=90,
            )
            assert proc.returncode == status, (command, proc)
            if expected:
                assert proc.stdout == f"{expected} {command} -- two words stdin", proc
                assert proc.stderr == "stderr", proc
            else:
                assert "tinsel" in proc.stderr.lower(), proc

        for name in ("fmt", "check"):
            dispatch(name, 2)
        for dest, label in [(path, "path"), (here, "sibling")]:
            helper = dest / "tinsel"
            helper.write_text(
                "#!/bin/sh\n"
                "test \"$#\" = 3 || exit 1\n"
                "read -r data || :\n"
                f'printf "%s %s %s %s %s" {label} "$1" "$2" "$3" "$data"\n'
                "printf stderr >&2\nexit 17\n"
            )
            helper.chmod(0o755)
            for name in ("fmt", "check"):
                dispatch(name, 17, label)


def exercise(binary, work):
    check_lookup(binary, work)
    def run(*args, status=0, stdin=""):
        proc = subprocess.run(
            [binary, *args], cwd=work, text=True, input=stdin,
            capture_output=True, timeout=90,
        )
        assert proc.returncode == status, (args, proc)
        return proc

    help_text = run("--help").stdout
    assert "santa check" in help_text and "santa fmt" in help_text
    assert "--write" in run("fmt", "--help").stdout
    assert run("--", "fmt").stdout.strip() == "43"
    assert run("fmt", stdin="1+2").stdout == "1 + 2\n"
    assert run("fmt", "--check", "fmt", status=1).stdout.strip() == "fmt"
    assert "+43" in run("fmt", "--diff", "fmt", status=1).stdout
    run("fmt", "--write", "fmt")
    assert (work / "fmt").read_text() == "43\n"
    run("fmt", "--check", "fmt")
    assert run("fmt", status=2, stdin="let =").stderr
    assert "tinsel check" in run("check", "--help").stdout
    assert run("--", "check").stdout.strip() == "42"
    assert "42" not in run("check", "-e", "puts(42)").stdout
    data = json.loads(run("check", "--json", "--types", "ok.santa").stdout)
    assert data["checked"] == 1 and data["diagnostics"] == 0
    assert data["files"][0]["types"]
    data = json.loads(run("check", "--json", ".", status=1).stdout)
    assert data["checked"] == 2 and data["diagnostics"] == 1
    assert data["files"][0]["diagnostics"][0]["code"] == "Type"
    proc = run("check", status=1, stdin="chunk(0, #[])")
    assert "Domain" in proc.stderr and "<stdin>:1:1" in proc.stderr
    assert run("check", "-e", "chunk(0)").returncode == 0
    assert run("check", "missing.santa", status=2).stderr
    assert run("check", "--bad", status=2).stderr


if __name__ == "__main__":
    engines = json.loads((ROOT / "implementations/engines.json").read_text())
    selected = sys.argv[1]
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        (work / "check").write_text("42")
        (work / "ok.santa").write_text('let s=join("-", "ab"); chunk(2,#[3,1,3])')
        (work / "bad.santa").write_text('join("", #{})')
        for name in engines if selected == "all" else [selected]:
            (work / "fmt").write_text("43")
            exercise(ROOT / "implementations" / name / engines[name]["binary"], work)
            print(f"{name} Tinsel dispatch passed")
