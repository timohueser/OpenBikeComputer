// Reads the power sensors of the Mac without root: smc [KEY ...]; with no key, all float keys that start with P. Reads only.
// clang -O2 -framework IOKit smc.c -o smc
#include <IOKit/IOKitLib.h>
#include <stdio.h>
#include <string.h>
typedef struct { uint32_t key; struct { char major, minor, build, reserved; uint16_t release; } vers; struct { uint16_t version, length; uint32_t cpu, gpu, mem; } limit;
    struct { uint32_t size, type; uint8_t attr; } info; uint8_t result, status, cmd; uint32_t data32; uint8_t bytes[32]; } Smc;
static io_connect_t c;
static int call(Smc *in, Smc *out) { size_t n = sizeof *out; return IOConnectCallStructMethod(c, 2, in, sizeof *in, out, &n) || out->result; }
static uint32_t code(const char *s) { return (uint32_t)s[0] << 24 | s[1] << 16 | s[2] << 8 | s[3]; }
static int value(uint32_t key, float *v) {
    Smc in = { .key = key, .cmd = 9 }, out = { 0 }; if (call(&in, &out)) return 0;
    if (out.info.type != code("flt ")) return 0;
    Smc get = { .key = key, .cmd = 5 }, got = { 0 }; get.info.size = out.info.size; if (call(&get, &got)) return 0;
    memcpy(v, got.bytes, 4); return 1;
}
int main(int n, char **a) {
    io_service_t s = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSMC"));
    if (!s || IOServiceOpen(s, mach_task_self(), 0, &c)) { fprintf(stderr, "no SMC\n"); return 1; }
    float v;
    if (n > 1) { for (int i = 1; i < n; i++) printf("%s%s=%.2f", i > 1 ? " " : "", a[i], value(code(a[i]), &v) ? v : -1); puts(""); return 0; }
    for (uint32_t i = 0; i < 4000; i++) { Smc in = { .cmd = 8, .data32 = i }, out = { 0 }; if (call(&in, &out)) break;
        char k[5] = { out.key >> 24, out.key >> 16, out.key >> 8, out.key, 0 }; if (k[0] == 'P' && value(out.key, &v) && v > 0.05) printf("%s %.2f\n", k, v); }
}
