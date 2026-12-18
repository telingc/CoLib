"""Print the site's public PKCS#1 key from its published CoLib-Setup.exe.

This reads only the public Windows installer. The Mac builder never needs
the publisher's profile, its private key or a member account.
"""
import base64
import re
import sys
from pathlib import Path


def encode(tag, data):
    length = len(data)
    if length < 128:
        size = bytes([length])
    else:
        n = (length.bit_length() + 7) // 8
        size = bytes([0x80 | n]) + length.to_bytes(n, "big")
    return bytes([tag]) + size + data


def integer(value):
    data = base64.b64decode(value, validate=True).lstrip(b"\0")
    if not data:
        raise ValueError("Empty public key field")
    return encode(2, (b"\0" if data[0] >= 128 else b"") + data)


def public_key(installer):
    # Both ASCII metadata and UTF-16LE .NET string literals may contain this.
    keys = set(re.findall(
        rb"<RSAKeyValue><Modulus>([A-Za-z0-9+/=]+)</Modulus>"
        rb"<Exponent>([A-Za-z0-9+/=]+)</Exponent></RSAKeyValue>",
        installer.read_bytes().replace(b"\0", b"")))
    if len(keys) != 1:
        raise ValueError("Expected a single CoLib update publisher")
    n, e = keys.pop()
    return base64.b64encode(encode(48, integer(n) + integer(e))).decode("ascii")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("Usage: python scripts/mac-public-key.py path/to/CoLib-Setup.exe")
    print(public_key(Path(sys.argv[1])))
