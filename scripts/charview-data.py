#!/usr/bin/env python3
"""Fabrique assets/charview/chars.tsv, les données du visualiseur de
caractères (MLG-365), depuis les fichiers publiés par Unicode.

Sources (à télécharger dans un dossier, puis passer ce dossier en argument) :

  emoji-test.txt              https://unicode.org/Public/emoji/latest/emoji-test.txt
  annotations-fr.json         cldr-json : cldr-annotations-full/annotations/fr/annotations.json
  annotations-en.json         cldr-json : cldr-annotations-full/annotations/en/annotations.json
  annotationsDerived-fr.json  cldr-json : cldr-annotations-derived-full/annotationsDerived/fr/annotations.json

Usage : python3 -I scripts/charview-data.py <dossier des sources> > assets/charview/chars.tsv

Une ligne par caractère, champs séparés par des tabulations :
  catégorie  caractère  nom anglais  nom français  mots-clés (|)  teintes (5, espace)
La catégorie est l'identifiant court de `src/charview.rs` (CATEGORIES).
"""

import json
import re
import sys
import unicodedata
from pathlib import Path

GROUPS = {
    "Smileys & Emotion": "smileys",
    "People & Body": "people",
    "Animals & Nature": "nature",
    "Food & Drink": "food",
    "Travel & Places": "travel",
    "Activities": "activities",
    "Objects": "objects",
    "Symbols": "symbols",
    "Flags": "flags",
}
TONES = ["light", "medium-light", "medium", "medium-dark", "dark"]
TONE_MODS = {chr(c) for c in range(0x1F3FB, 0x1F400)}


def strip_vs(s):
    return s.replace("️", "")


def clean(s):
    # espace fine insécable de CLDR avant les deux-points
    return s.replace(" ", " ").replace("\t", " ").strip()


def load(src, name, key):
    return json.loads((src / name).read_text())[key]["annotations"]


def char_category(c):
    o = ord(c)
    cat = unicodedata.category(c)
    if (
        0x2190 <= o <= 0x21FF
        or 0x27F0 <= o <= 0x27FF
        or 0x2900 <= o <= 0x297F
        or 0x2B00 <= o <= 0x2BFF
    ):
        return "arrows"
    if cat == "Sc":
        return "currency"
    if cat == "Sm" or 0x2200 <= o <= 0x22FF:
        return "math"
    if cat.startswith("P"):
        return "punctuation"
    return "signs"


def main():
    src = Path(sys.argv[1])
    fr = load(src, "annotations-fr.json", "annotations")
    fr_d = load(src, "annotationsDerived-fr.json", "annotationsDerived")
    en = load(src, "annotations-en.json", "annotations")

    def fr_of(ch):
        k = strip_vs(ch)
        a = fr.get(k) or fr.get(ch) or fr_d.get(k) or fr_d.get(ch) or {}
        return a

    def en_of(ch):
        k = strip_vs(ch)
        return en.get(k) or en.get(ch) or {}

    rows = []  # [cat, ch, en, fr, kw, tones(dict)]
    by_name = {}
    seen = set()
    group = None
    version = ""
    for line in (src / "emoji-test.txt").read_text().splitlines():
        if line.startswith("# Version:"):
            version = line.split(":", 1)[1].strip()
        m = re.match(r"# group: (.*)", line)
        if m:
            group = GROUPS.get(m.group(1).strip())
            continue
        if not line or line.startswith("#") or group is None:
            continue
        m = re.match(r"([0-9A-F ]+);\s*fully-qualified\s*#\s*\S+\s+E[\d.]+\s+(.*)", line)
        if not m:
            continue
        ch = "".join(chr(int(x, 16)) for x in m.group(1).split())
        name = m.group(2).strip()
        tm = re.match(r"(.*): (light|medium-light|medium|medium-dark|dark) skin tone$", name)
        if tm and tm.group(1) in by_name:
            by_name[tm.group(1)][5][TONES.index(tm.group(2))] = ch
            continue
        if any(c in TONE_MODS for c in ch):
            # teintes mêlées (couples de deux teintes) : pas proposées
            continue
        a = fr_of(ch)
        fr_name = clean((a.get("tts") or [""])[0])
        kw = []
        for w in (a.get("default") or []) + (en_of(ch).get("default") or []):
            w = clean(w)
            if w and w not in kw and w != fr_name and w != name:
                kw.append(w)
        row = [group, ch, name, fr_name or name, "|".join(kw), [None] * 5]
        rows.append(row)
        by_name[name] = row
        seen.add(strip_vs(ch))

    # Caractères spéciaux : ceux que CLDR nomme et qui ne sont pas des emoji.
    specials = []
    for k, a in fr.items():
        if len(k) != 1 or k in seen or k in TONE_MODS:
            continue
        if k.isalnum() and k.isascii():
            continue
        if unicodedata.category(k).startswith(("C", "Z")):
            continue
        e = en_of(k)
        en_name = clean((e.get("tts") or [""])[0]) or unicodedata.name(k, "").lower()
        fr_name = clean((a.get("tts") or [""])[0]) or en_name
        if not en_name:
            continue
        kw = []
        for w in (a.get("default") or []) + (e.get("default") or []):
            w = clean(w)
            if w and w not in kw and w != fr_name and w != en_name:
                kw.append(w)
        specials.append([char_category(k), k, en_name, fr_name, "|".join(kw), [None] * 5])
    specials.sort(key=lambda r: (r[0], ord(r[1])))

    out = sys.stdout
    out.write(
        "# Données du visualiseur de caractères (MLG-365), fabriquées par "
        "scripts/charview-data.py.\n"
        f"# Unicode emoji {version} (emoji-test.txt) et CLDR (annotations fr, en), "
        "Unicode License v3.\n"
    )
    for cat, ch, en_name, fr_name, kw, tones in rows + specials:
        t = " ".join(tones) if all(tones) else ""
        out.write(f"{cat}\t{ch}\t{en_name}\t{fr_name}\t{kw}\t{t}\n")


if __name__ == "__main__":
    main()
