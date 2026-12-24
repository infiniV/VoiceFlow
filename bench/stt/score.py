"""Scoring for the speech benchmark. Words are compared after Whisper's English normaliser (the Open ASR Leaderboard's);
punctuation is compared on the words both sides agree on, so a wrong word does not also count as a wrong mark."""
import json, random, re
from collections import defaultdict
from functools import lru_cache

from whisper_normalizer.english import EnglishTextNormalizer

_norm = EnglishTextNormalizer()
FILLERS = {"um", "umm", "uh", "uhh", "uhm", "erm", "er", "ah", "hmm", "hm", "mm", "mhm"}


@lru_cache(maxsize=None)
def words(text):
    return tuple(_norm(text.replace("*", "").replace("’", "'")).split())


def align(a, b):
    """Levenshtein path as (i, j) pairs; None marks an insertion or a deletion."""
    n, m = len(a), len(b)
    d = [list(range(m + 1))]
    for i in range(1, n + 1):
        prev, row = d[-1], [i] + [0] * m
        x = a[i - 1]
        for j in range(1, m + 1):
            c = prev[j - 1] + (x != b[j - 1])
            if prev[j] + 1 < c:
                c = prev[j] + 1
            if row[j - 1] + 1 < c:
                c = row[j - 1] + 1
            row[j] = c
        d.append(row)
    path, i, j = [], n, m
    while i or j:
        if i and j and d[i][j] == d[i - 1][j - 1] + (a[i - 1] != b[j - 1]):
            i, j = i - 1, j - 1
            path.append((i, j))
        elif i and d[i][j] == d[i - 1][j] + 1:
            i -= 1
            path.append((i, None))
        else:
            j -= 1
            path.append((None, j))
    return path[::-1]


@lru_cache(maxsize=None)
def edits(ref, hyp):
    a, b = words(ref), words(hyp)
    s = sum(1 for i, j in align(a, b) if i is None or j is None or a[i] != b[j])
    return s, len(a)


def marked(text):
    """(word, closing mark) pairs of the raw text; the mark is '.', ',' or ''."""
    out = []
    for w in text.replace("*", "").split():
        core = re.sub(r"[^\w']", "", w.lower())
        tail = re.search(r"[.?!,;:]*[\"')\]]*$", w)[0]
        mark = "." if re.search(r"[.?!]", tail) else "," if re.search(r"[,;:]", tail) else ""
        if core:
            out.append((core, mark, w[:1].isupper()))
        elif out and mark:
            out[-1] = (out[-1][0], mark, out[-1][2])
    return out


@lru_cache(maxsize=None)
def punct(ref, hyp):
    """Counts over agreed words: sentence ends hit, missed, invented; commas hit, missed, invented; agreed words."""
    a, b = marked(ref), marked(hyp)
    c = defaultdict(int)
    for i, j in align([x[0] for x in a], [x[0] for x in b]):
        if i is None or j is None or a[i][0] != b[j][0]:
            continue
        c["n"] += 1
        r, h = a[i][1], b[j][1]
        for m, k in ((".", "end"), (",", "comma")):
            c[k + "_hit"] += r == m and h == m
            c[k + "_miss"] += r == m and h != m
            c[k + "_new"] += r != m and h == m
        # The last word of a clip always ends a sentence, so it says nothing about breaks inside the clip.
        c["break_new"] += h == "." and r != "." and i < len(a) - 1
        c["break_mid"] += h == "." and r == "" and i < len(a) - 1
    return dict(c)


def f1(hit, miss, new):
    return 200 * hit / max(1, 2 * hit + miss + new)


def squash(t):
    return re.sub(r"[^a-z0-9]", "", t.lower())


def entities(row, hyp):
    """Share of the clip's structured values (names, flags, paths, numbers) present in canonical or spoken form."""
    es = row.get("entities") or []
    h, hn = squash(hyp), " ".join(words(hyp))
    ok = sum(1 for e in es if squash(e["canonical"]) in h or squash(e["acoustic"]) in h or " ".join(words(e["canonical"])) in hn)
    return ok, len(es)


def boot(pairs, n=1000, seed=3):
    """95% interval of sum(errors)/sum(words), resampling clips."""
    rnd = random.Random(seed)
    xs = []
    for _ in range(n):
        s = [pairs[rnd.randrange(len(pairs))] for _ in pairs]
        xs.append(100 * sum(e for e, _ in s) / max(1, sum(w for _, w in s)))
    xs.sort()
    return xs[int(0.025 * n)], xs[int(0.975 * n)]


def paired(rows, per, n=2000, seed=3):
    """'A B change [95% interval]' for ((errors, words) of A, (errors, words) of B) per clip, resampling clips."""
    rnd = random.Random(seed)
    rate = lambda s, k: per * sum(r[k][0] for r in s) / max(1, sum(r[k][1] for r in s))
    ds = sorted(rate(s, 1) - rate(s, 0) for s in ([rows[rnd.randrange(len(rows))] for _ in rows] for _ in range(n)))
    a, b = rate(rows, 0), rate(rows, 1)
    return f"{a:5.2f} {b:5.2f} {b - a:+6.2f} [{ds[int(0.025 * n)]:+.2f}, {ds[int(0.975 * n)]:+.2f}]"


def pct(xs, q):
    xs = sorted(xs)
    return xs[min(len(xs) - 1, int(q * len(xs)))] if xs else 0.0


def load(path):
    return [json.loads(l) for l in open(path, encoding="utf-8")]


def score(manifest, rows, transform=lambda t: t):
    """Per-set metrics for one output file. `manifest` maps id -> fixture row."""
    by = defaultdict(list)
    for r in rows:
        by[r["set"]].append((manifest[r["id"]], {**r, "text": transform(r["text"])}))
    out = {}
    for s, items in by.items():
        if s == "hush":
            continue
        pairs = [edits(m["ref"], r["text"]) for m, r in items]
        nofill = [edits(" ".join(w for w in words(m["ref"]) if w not in FILLERS), r["text"]) for m, r in items]
        lo, hi = boot(pairs)
        after = [r.get("release_audio_ms", 0) / 1000 for _, r in items]
        res = {
            "clips": len(items), "words": sum(w for _, w in pairs),
            "wer": 100 * sum(e for e, _ in pairs) / max(1, sum(w for _, w in pairs)), "lo": lo, "hi": hi,
            "wer_nofill": 100 * sum(e for e, _ in nofill) / max(1, sum(w for _, w in nofill)),
            "p50": pct(after, 0.5), "p95": pct(after, 0.95), "max": max(after),
            "work": sum(r.get("release_audio_ms", 0) + r.get("held_audio_ms", 0) for _, r in items) / max(1, sum(r["audio_ms"] for _, r in items)),
            "errors": sum(1 for _, r in items if r.get("error")), "empty": sum(1 for m, r in items if not r["text"].strip()),
        }
        if any(m.get("punct") for m, _ in items):
            t = defaultdict(int)
            for m, r in items:
                for k, v in punct(m["ref"], r["text"]).items():
                    t[k] += v
            res["end_f1"] = f1(t["end_hit"], t["end_miss"], t["end_new"])
            res["comma_f1"] = f1(t["comma_hit"], t["comma_miss"], t["comma_new"])
            res["false_breaks"] = 1000 * t["break_new"] / max(1, t["n"])
            res["mid_breaks"] = 1000 * t["break_mid"] / max(1, t["n"])
        if any(m.get("clean") for m, _ in items):
            p = [edits(m["clean"], r["text"]) for m, r in items]
            res["clean_wer"] = 100 * sum(e for e, _ in p) / max(1, sum(w for _, w in p))
        if any(m.get("entities") for m, _ in items):
            e = [entities(m, r["text"]) for m, r in items]
            res["entity"] = 100 * sum(a for a, _ in e) / max(1, sum(b for _, b in e))
        out[s] = res
    return out


CAPTION = re.compile(r"\[[^\]]*\]|\([^)]*\)|\*[^*]*\*|[♪♫]")


def hush(manifest, rows):
    """Clips without a voice where words came out, per category, and the speech-with-silence WER."""
    t = defaultdict(lambda: [0, 0])
    speech, samples = [], []
    for r in rows:
        if r["set"] != "hush":
            continue
        m = manifest[r["id"]]
        text = CAPTION.sub(" ", r["text"])
        if m["ref"]:
            speech.append(edits(m["ref"], text))
            continue
        bad = bool(re.search(r"\w", text))
        t[m["group"]][0] += bad
        t[m["group"]][1] += 1
        if bad:
            samples.append((m["id"], text.strip()[:80]))
    return dict(t), 100 * sum(e for e, _ in speech) / max(1, sum(w for _, w in speech)), samples
