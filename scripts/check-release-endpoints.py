import mmap
import sys

for path in sys.argv[1:]:
    with open(path, "rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as binary:
        for marker in (b"clerk.accounts.dev", b"relay-dev-"):
            if binary.find(marker) >= 0:
                sys.exit(f"{path} contains development endpoint {marker.decode()}")
