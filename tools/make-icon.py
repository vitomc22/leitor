#!/usr/bin/env python3
"""Gera o ícone (livro aberto) em PNG sem dependências."""
import struct, sys, zlib

def png(path, n):
    px = []
    for y in range(n):
        row = []
        for x in range(n):
            u, v = x / n, y / n
            c = (0, 61, 165)  # fundo azul
            left = 0.16 <= u <= 0.49 and 0.24 <= v <= 0.78
            right = 0.51 <= u <= 0.84 and 0.24 <= v <= 0.78
            if left or right:
                c = (255, 255, 255)
                for k in range(4):  # linhas de texto
                    yy = 0.34 + k * 0.1
                    if abs(v - yy) < 0.018 and (0.22 <= u <= 0.44 or 0.56 <= u <= 0.78):
                        c = (0, 0, 0)
            row += c
        px.append(bytes([0] + row))
    raw = zlib.compress(b"".join(px), 9)
    def chunk(t, d):
        return struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", n, n, 8, 2, 0, 0, 0)) + chunk(b"IDAT", raw) + chunk(b"IEND", b""))

png(sys.argv[1], int(sys.argv[2]))
