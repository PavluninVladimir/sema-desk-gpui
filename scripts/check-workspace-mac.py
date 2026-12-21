#!/usr/bin/env python3
"""Изолированная проверка собственного серверного бинарника на macOS."""
import json
import os
from pathlib import Path
import secrets
import subprocess
import sys
import tempfile


def main():
    if len(sys.argv) != 2 or sys.platform != "darwin":
        sys.exit("На macOS укажите путь к тестовой сборке sema-server")
    server = Path(sys.argv[1]).resolve(strict=True)
    sandbox = Path("/usr/bin/sandbox-exec")
    if not server.is_file() or not os.access(server, os.X_OK) or not sandbox.is_file():
        sys.exit("Нужны исполняемый файл Сёмы и sandbox-exec")
    root = Path(__file__).resolve().parents[1]
    result = subprocess.run(
        ["cargo", "test", "--offline", "--locked", "--no-run", "--message-format=json"],
        cwd=root, check=True, stdout=subprocess.PIPE, text=True,
    )
    tests = [item["executable"] for item in map(json.loads, result.stdout.splitlines())
             if item.get("executable") and item["profile"]["test"]]
    if len(tests) != 1:
        sys.exit("Ожидался один тестовый бинарник Desktop")
    policy = ('(version 1)(allow default)(deny network-outbound (remote ip "*:*"))'
              '(allow network-outbound (remote ip "localhost:*"))')
    for mode in ("socket", "port"):
        print("Проверка транспорта", mode, flush=True)
        # Короткий путь оставляет место для имени Unix-сокета.
        with tempfile.TemporaryDirectory(dir="/private/tmp", prefix="sema-sd07-") as home:
            runtime = {
                "HOME": home, "TMPDIR": home, "PATH": os.environ["PATH"],
                "SEMA_DESK_LINK": mode, "SEMA_DESK_SERVER": str(server),
                "SEMA_DESK_DATA": str(Path(home) / "profile"),
                "SEMA_DESK_UPDATE_URL": "http://127.0.0.1:1/",
                "SEMA_DESK_KEY": secrets.token_hex(32),
            }
            run = subprocess.run(
                [str(sandbox), "-p", policy, tests[0], "--ignored", "--exact",
                 "server::workspace_launch::isolated_restart"],
                cwd=home, env=runtime, check=True, stdout=subprocess.PIPE, text=True,
            )
            print(run.stdout, end="")
            if "1 passed;" not in run.stdout:
                sys.exit("Проверка запуска не была выполнена")


if __name__ == "__main__":
    main()
