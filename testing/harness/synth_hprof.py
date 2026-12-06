"""Synthetic HPROF writer (stdlib only, streaming, constant memory).

Lets the test team produce dumps of any size / ID width / format variant
without a JVM big enough to hold the heap -- which is the only way to reach
M/L/XL tiers on an 8 GB machine, and the only way to get 4-byte IDs, the
1.0.1 HEAP_DUMP (0x0C) layout or Android-style 1.0.3 sub-records at all.

    py synth_hprof.py OUT.hprof --nodes N [--filler-mb MB] [--id-size 4|8]
                      [--version 1.0.1|1.0.2|1.0.3] [--android] [--distinct K]

Heap shape (ground truth written to OUT.expected.json):
  com.synth.Holder      1 instance, static NODES -> Object[] of the first 1000 nodes
  com.synth.Node        N instances: key (String), next (Node), value (long)
  java.lang.String      K distinct keys (shared), each with a byte[] value
  byte[]                K string bodies + filler arrays (64 KB each)
"""

import argparse
import json
import os
import struct

ap = argparse.ArgumentParser()
ap.add_argument("out")
ap.add_argument("--nodes", type=int, default=100000)
ap.add_argument("--distinct", type=int, default=1000)
ap.add_argument("--filler-mb", type=int, default=0)
ap.add_argument("--id-size", type=int, default=8, choices=(4, 8))
ap.add_argument("--version", default="1.0.2")
ap.add_argument("--android", action="store_true", help="add a 0xFE HEAP_DUMP_INFO sub-record")
A = ap.parse_args()

ISZ = A.id_size
IDF = ">I" if ISZ == 4 else ">Q"
SEG_LIMIT = 256 * 1024 * 1024


class W:
    def __init__(self, path):
        self.f = open(path, "wb", buffering=8 * 1024 * 1024)
        self.seg = []
        self.seg_len = 0
        self.next_id = 0x1000
        self.heap_tag = 0x0C if A.version == "1.0.1" else 0x1C

    def nid(self):
        self.next_id += 16
        return self.next_id

    def rid(self, v):
        return struct.pack(IDF, v)

    def record(self, tag, body):
        self.f.write(struct.pack(">BII", tag, 0, len(body)))
        self.f.write(body)

    def sub(self, b):
        self.seg.append(b)
        self.seg_len += len(b)
        if self.seg_len >= SEG_LIMIT:
            self.flush_seg()

    def flush_seg(self):
        if not self.seg:
            return
        self.f.write(struct.pack(">BII", self.heap_tag, 0, self.seg_len))
        for b in self.seg:
            self.f.write(b)
        self.seg, self.seg_len = [], 0


w = W(A.out)
w.f.write(("JAVA PROFILE %s" % A.version).encode() + b"\0")
w.f.write(struct.pack(">IQ", ISZ, 0))

strings = {}


def sid(text):
    if text not in strings:
        i = w.nid()
        strings[text] = i
        w.record(0x01, w.rid(i) + text.encode("utf-8"))
    return strings[text]


classes = {}
serial = [0]


def load_class(name):
    cid = w.nid()
    serial[0] += 1
    w.record(0x02, struct.pack(">I", serial[0]) + w.rid(cid) + struct.pack(">I", 0) + w.rid(sid(name.replace(".", "/"))))
    classes[name] = cid
    return cid


OBJ, BYTE, INT, LONG = 2, 8, 10, 11
TSIZE = {OBJ: ISZ, BYTE: 1, INT: 4, LONG: 8}

C_OBJECT = load_class("java.lang.Object")
C_STRING = load_class("java.lang.String")
C_NODE = load_class("com.synth.Node")
C_HOLDER = load_class("com.synth.Holder")
C_OBJARR = load_class("[Ljava.lang.Object;")
LAYOUT = {
    C_OBJECT: [],
    C_STRING: [("value", OBJ), ("coder", BYTE), ("hash", INT)],
    C_NODE: [("key", OBJ), ("next", OBJ), ("value", LONG)],
    C_HOLDER: [],
    C_OBJARR: [],
}
SUPER = {C_OBJECT: 0, C_STRING: C_OBJECT, C_NODE: C_OBJECT, C_HOLDER: C_OBJECT, C_OBJARR: C_OBJECT}
first_nodes_arr = w.nid()

for name, cid in classes.items():
    statics = []
    if cid == C_HOLDER:
        statics = [(sid("NODES"), OBJ, w.rid(first_nodes_arr))]
    body = bytearray()
    body += w.rid(cid) + struct.pack(">I", 0) + w.rid(SUPER[cid]) + w.rid(0) * 5
    body += struct.pack(">I", sum(TSIZE[t] for _n, t in LAYOUT[cid]))
    body += struct.pack(">H", 0)
    body += struct.pack(">H", len(statics))
    for n, t, v in statics:
        body += w.rid(n) + bytes([t]) + v
    body += struct.pack(">H", len(LAYOUT[cid]))
    for fname, t in LAYOUT[cid]:
        body += w.rid(sid(fname)) + bytes([t])
    w.sub(b"\x20" + bytes(body))
    w.sub(b"\x05" + w.rid(cid))          # ROOT_STICKY_CLASS

if A.android:
    # Android HEAP_DUMP_INFO: u4 heap type, id heap name string
    w.sub(b"\xFE" + struct.pack(">I", 0) + w.rid(sid("default")))

# distinct key strings
str_ids = []
for k in range(A.distinct):
    text = ("key-%06d" % k).encode("latin-1")
    arr = w.nid()
    w.sub(b"\x23" + w.rid(arr) + struct.pack(">IIB", 0, len(text), BYTE) + text)
    s = w.nid()
    w.sub(b"\x21" + w.rid(s) + struct.pack(">I", 0) + w.rid(C_STRING) +
          struct.pack(">I", ISZ + 1 + 4) + w.rid(arr) + b"\x00" + struct.pack(">i", 0))
    str_ids.append(s)

# nodes: a linked chain, keyed by repeating strings
node_ids = []
prev = 0
nb = struct.pack(">I", ISZ * 2 + 8)
head = struct.pack(">I", 0) + w.rid(C_NODE) + nb
for i in range(A.nodes):
    oid = w.nid()
    w.sub(b"\x21" + w.rid(oid) + head + w.rid(str_ids[i % A.distinct]) + w.rid(prev) + struct.pack(">q", i))
    prev = oid
    if i < 1000:
        node_ids.append(oid)

# holder static points at an Object[] of the first 1000 nodes; root it too
w.sub(b"\x22" + w.rid(first_nodes_arr) + struct.pack(">II", 0, len(node_ids)) + w.rid(C_OBJARR) +
      b"".join(w.rid(x) for x in node_ids))
w.sub(b"\x01" + w.rid(prev) + w.rid(0))   # ROOT_JNI_GLOBAL on the chain head

filler = 0
chunk = 64 * 1024
blob = b"\x5a" * chunk
for _ in range((A.filler_mb * 1024 * 1024) // chunk):
    w.sub(b"\x23" + w.rid(w.nid()) + struct.pack(">IIB", 0, chunk, BYTE) + blob)
    filler += 1

w.flush_seg()
w.record(0x2C, b"")    # HEAP_DUMP_END
w.f.close()

exp = {"scenario": "synthetic", "id_size": ISZ, "version": A.version, "android": A.android,
       "com.synth.Node": A.nodes, "java.lang.String": A.distinct,
       "byte[]": A.distinct + filler, "[Ljava.lang.Object;": 1, "distinct_keys": A.distinct,
       "objects_total": A.nodes + 2 * A.distinct + filler + 1,
       "bytes": os.path.getsize(A.out)}
base = A.out[:-6] if A.out.endswith(".hprof") else A.out
with open(base + ".expected.json", "w", encoding="utf-8") as fh:
    json.dump(exp, fh, indent=1)
print(json.dumps(exp))
