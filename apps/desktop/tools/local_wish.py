"""Replace this process with the isolated, one-shot NDJSON worker."""
from contextlib import ExitStack
import os
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from local_plan import ModelBusy, command


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(2)
    with ExitStack() as stack:
        try:
            args, fds = command(stack, *sys.argv[1:], studio=True)
        except ModelBusy:
            sys.exit(75)
        for fd in fds:
            os.set_inheritable(fd, True)
        # No intermediary with a copy of the prompt. Closing the Qt request
        # terminates bwrap, whose --die-with-parent covers the inference task.
        os.execve(args[0], args, {"LANG": "C"})
