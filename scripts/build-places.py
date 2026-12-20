#!/usr/bin/env python3
"""Builds crates/sergi-index/data/places.bin: GeoNames' places of 5000 people or more (cities5000.txt) with their
first-level division's name (admin1CodesASCII.txt), for naming where a photo was taken without the network.

Data: GeoNames (https://www.geonames.org), CC BY 4.0. Download both files from https://download.geonames.org/export/dump/
(cities5000.zip unzipped) and run: scripts/build-places.py cities5000.txt admin1CodesASCII.txt

Format (little-endian): b"PLC1", u32 divisions, u32 places; each division: 2 bytes of its country's code, u8 length,
its name in UTF-8; each place: f32 latitude, f32 longitude, u16 its division (0xFFFF: none, the country only).
"""
import struct
import sys
from pathlib import Path

cities, admin1 = sys.argv[1], sys.argv[2]

names = {}
for line in open(admin1, encoding="utf-8"):
    f = line.rstrip("\n").split("\t")
    if len(f) >= 2:
        names[f[0]] = f[1]

divisions, index, places = [], {}, []
for line in open(cities, encoding="utf-8"):
    f = line.rstrip("\n").split("\t")
    lat, lon, country, code = float(f[4]), float(f[5]), f[8], f[10]
    if len(country) != 2:
        continue
    key = f"{country}.{code}"
    d = 0xFFFF
    if key in names:
        if key not in index:
            index[key] = len(divisions)
            divisions.append((country, names[key]))
        d = index[key]
    places.append((lat, lon, d))

out = bytearray(b"PLC1")
out += struct.pack("<II", len(divisions), len(places))
for country, name in divisions:
    b = name.encode("utf-8")[:255]
    out += country.encode("ascii") + bytes([len(b)]) + b
for lat, lon, d in places:
    out += struct.pack("<ffH", lat, lon, d)

target = Path(__file__).resolve().parent.parent / "crates/sergi-index/data/places.bin"
target.parent.mkdir(parents=True, exist_ok=True)
target.write_bytes(out)
print(f"{len(places)} places, {len(divisions)} divisions, {len(out)} bytes -> {target}")
