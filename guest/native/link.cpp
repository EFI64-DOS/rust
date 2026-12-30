// SPDX-License-Identifier: MIT
// rustc's GNU linker interface -> LLVM COFF -> relocatable EDOS v1.
#include "lld/Common/Driver.h"
#include "llvm/Support/raw_ostream.h"
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <string>
#include <sys/stat.h>
#include <unistd.h>
#include <vector>
LLD_HAS_DRIVER(coff)
using namespace std;
using Bytes = vector<unsigned char>;
[[noreturn]] static void fail(const char *why) {
  fprintf(stderr, "rust-link: %s\n", why);
  exit(1);
}
template <typename T> static T get(const Bytes &b, size_t p) {
  if (p > b.size() || sizeof(T) > b.size() - p)
    fail("bad PE bounds");
  T t;
  memcpy(&t, b.data() + p, sizeof t);
  return t;
}
struct Header {
  uint32_t magic;
  uint16_t version, flags;
  uint64_t entry, used, size, table;
  uint32_t count, stack;
  uint64_t base, split;
};
static_assert(sizeof(Header) == 64);
static void package(const string &path, const string &out) {
  FILE *f = fopen(path.c_str(), "rb");
  if (!f || fseek(f, 0, SEEK_END))
    fail("cannot read linker output");
  long n = ftell(f);
  if (n < 64)
    fail("empty linker output");
  rewind(f);
  Bytes pe(n);
  if (fread(pe.data(), 1, n, f) != size_t(n))
    fail("short PE read");
  fclose(f);
  unlink(path.c_str());
  size_t p = get<uint32_t>(pe, 60), opt = p + 24;
  auto word = [&](size_t pos) { return get<uint32_t>(pe, pos); };
  if (word(p) != 0x4550 || get<uint16_t>(pe, opt) != 0x20b ||
      get<uint64_t>(pe, opt + 120) || get<uint64_t>(pe, opt + 184) ||
      get<uint64_t>(pe, opt + 216))
    fail("expected static PE32+");
  uint32_t size = word(opt + 56), split = size, used = 0;
  if (size < 4096 || size > 0x7fc00000)
    fail("bad image size");
  Bytes image(size);
  size_t s = opt + get<uint16_t>(pe, p + 20);
  for (unsigned i = 0; i < get<uint16_t>(pe, p + 6); ++i, s += 40) {
    uint32_t va = word(s + 12), len = word(s + 16), off = word(s + 20),
             flags = word(s + 36);
    if (flags & 0x80000000)
      split = min(split, va);
    if ((flags & 0x20000000) && va >= split)
      fail("writable code");
    if (!len)
      continue;
    if (va > size || len > size - va || off > pe.size() ||
        len > pe.size() - off)
      fail("invalid section");
    memcpy(image.data() + va, pe.data() + off, len);
    if (memcmp(pe.data() + s, ".reloc", 6))
      used = max(used, va + len);
  }
  uint32_t entry = word(opt + 16);
  if (entry >= split || split > used || split % 4096)
    fail("invalid page boundary");
  vector<uint64_t> sites;
  size_t pos = word(opt + 152), end = pos + word(opt + 156);
  if (end > size)
    fail("invalid relocation directory");
  while (pos < end) {
    uint32_t page = get<uint32_t>(image, pos),
             span = get<uint32_t>(image, pos + 4);
    if (span < 8 || span % 2 || span > end - pos)
      fail("invalid relocations");
    for (size_t j = 8; j < span; j += 2) {
      auto item = get<uint16_t>(image, pos + j);
      if (!item)
        continue;
      uint64_t rva = uint64_t(page) + (item & 4095);
      if (item >> 12 != 10 || rva + 8 > used)
        fail("invalid DIR64 relocation");
      sites.push_back(rva);
    }
    pos += span;
  }
  sort(sites.begin(), sites.end());
  uint32_t unwind[] = {word(opt + 136), word(opt + 140), used};
  memcpy(image.data(), unwind, sizeof unwind);
  Header h = {0x534f4445, 1,
              31,         entry,
              used,       size,
              64 + used,  uint32_t(sites.size()),
              4194304,    get<uint64_t>(pe, opt + 24),
              split};
  f = fopen(out.c_str(), "wb");
  if (!f || fwrite(&h, 1, 64, f) != 64 ||
      fwrite(image.data(), 1, used, f) != used ||
      fwrite(sites.data(), 8, sites.size(), f) != sites.size() || fclose(f))
    fail("write failed");
  // Set execute bits only for classes allowed to read the linked image.
  struct stat st;
  if (stat(out.c_str(), &st) ||
      chmod(out.c_str(), (st.st_mode & 0666) | ((st.st_mode & 0444) >> 2)))
    fail("cannot mark linked image executable");
}
int main(int argc, char **argv) {
  vector<string> args = {"lld-link",      "/machine:x64", "/subsystem:console",
                         "/nodefaultlib", "/opt:ref",     "/entry:_start",
                         "/dynamicbase"};
  // LLVM passes i128 operands indirectly on this triple. Prefer its ABI
  // over the generic four-register compiler_builtins definitions.
  args.push_back("/usr/lib/rustlib/x86_64-unknown-efi64dos/libedosbuiltins.a");
  string out;
  for (int i = 1; i < argc; i++) {
    string a = argv[i];
    if (a == "-o" && i + 1 < argc)
      out = argv[++i];
    else if (a == "-L" && i + 1 < argc)
      args.push_back(string("/libpath:") + argv[++i]);
    else if (a.starts_with("-L"))
      args.push_back("/libpath:" + a.substr(2));
    else if (a.starts_with("-l"))
      args.push_back("lib" + a.substr(2) + ".a");
    else if (a == "-z" && i + 1 < argc)
      ++i;
    else if (a == "-Bstatic" || a == "-Bdynamic" || a == "--gc-sections" ||
             a == "-static" || a == "-nostdlib" || a == "--eh-frame-hdr" ||
             a == "--as-needed" || a == "--no-as-needed" || a == "-O1" ||
             a == "-s" || a == "--strip-debug" || a == "--strip-all")
      continue;
    else if (a.starts_with("-"))
      fail(a.c_str());
    else
      args.push_back(a);
  }
  if (out.empty())
    fail("missing -o");
  string tmp = out + ".pe";
  args.push_back("/out:" + tmp);
  for (auto f : {"syscalls.obj", "glue.obj", "libefi64dos_musl.a"})
    args.push_back(string("/usr/lib/rustlib/x86_64-unknown-efi64dos/") + f);
  vector<const char *> ptr;
  for (auto &a : args)
    ptr.push_back(a.c_str());
  if (!lld::coff::link(ptr, llvm::outs(), llvm::errs(), false, false))
    return 1;
  package(tmp, out);
}
