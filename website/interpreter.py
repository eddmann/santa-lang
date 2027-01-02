"""Publish the reference interpreter used by the live article and downloads."""

import shutil
import sys

from reference import INTERPRETER, ROOT, SHARED

sys.path.insert(0, str(INTERPRETER.parent))
import bundle


def publish(out):
    for path in [*INTERPRETER.parent.glob("*.santa"), *SHARED.rglob("*.santa")]:
        target = out / path.relative_to(ROOT)
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
    (out / "interpreter.santa").write_text(bundle.interpreter())
    (out / "runner.santa").write_text(bundle.runner())
