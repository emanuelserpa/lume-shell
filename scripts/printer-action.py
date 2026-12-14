#!/usr/bin/env python3
import json
from pathlib import Path
import shutil
import sys

sys.dont_write_bytecode = True

_SCRIPTS_DIR = str(Path(__file__).resolve().parent)
if _SCRIPTS_DIR not in sys.path:
    sys.path.insert(0, _SCRIPTS_DIR)

from command_utils import run_command


def out(ok, error=None):
    print(json.dumps({"ok": ok, "version": 1, "error": error}, ensure_ascii=False))


def main(argv=None):
    args = sys.argv[1:] if argv is None else argv
    if not args:
        out(False, "Ação de impressora ausente.")
        return 1

    if args[0] == "cancel":
        if len(args) < 2:
            out(False, "ID do trabalho ausente.")
            return 1
        cancel = shutil.which("cancel")
        if not cancel:
            out(False, "Comando cancel não encontrado.")
            return 1
        rc, stdout, stderr = run_command(
            [cancel, args[1]],
            timeout=10,
            timeout_message="Tempo esgotado ao cancelar trabalho de impressão.",
        )
        if rc == 0:
            out(True)
        else:
            out(False, stderr or stdout or "Falha ao cancelar trabalho.")
        return rc

    out(False, "Ação desconhecida.")
    return 1

if __name__ == "__main__":
    raise SystemExit(main())
