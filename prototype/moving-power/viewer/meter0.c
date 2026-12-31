// Samples power without root: IOReport's energy counters (GPU, CPU, DRAM), the GPU's performance states, and the battery's system load.
// meter0 SECONDS [LABEL] prints one JSON line with the means. ROOT=PID adds the processor's watts of that process and its children.
// clang -O2 -fblocks -framework CoreFoundation -framework IOKit -lIOReport meter0.c -o meter0
#include <CoreFoundation/CoreFoundation.h>
#include <IOKit/IOKitLib.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <mach/mach_time.h>
#include <libproc.h>
#include <sys/resource.h>
#include <sys/sysctl.h>
typedef struct IOReportSubscription *IOReportSubscriptionRef;
typedef CFDictionaryRef IOReportSampleRef;
extern CFMutableDictionaryRef IOReportCopyChannelsInGroup(CFStringRef, CFStringRef, uint64_t, uint64_t, uint64_t);
extern void IOReportMergeChannels(CFMutableDictionaryRef, CFMutableDictionaryRef, CFTypeRef);
extern IOReportSubscriptionRef IOReportCreateSubscription(void *, CFMutableDictionaryRef, CFMutableDictionaryRef *, uint64_t, CFTypeRef);
extern CFDictionaryRef IOReportCreateSamples(IOReportSubscriptionRef, CFMutableDictionaryRef, CFTypeRef);
extern CFDictionaryRef IOReportCreateSamplesDelta(CFDictionaryRef, CFDictionaryRef, CFTypeRef);
extern void IOReportIterate(CFDictionaryRef, int (^)(IOReportSampleRef));
extern CFStringRef IOReportChannelGetGroup(IOReportSampleRef);
extern CFStringRef IOReportChannelGetSubGroup(IOReportSampleRef);
extern CFStringRef IOReportChannelGetChannelName(IOReportSampleRef);
extern CFStringRef IOReportChannelGetUnitLabel(IOReportSampleRef);
extern int64_t IOReportSimpleGetIntegerValue(IOReportSampleRef, int32_t);
extern int32_t IOReportStateGetCount(IOReportSampleRef);
extern CFStringRef IOReportStateGetNameForIndex(IOReportSampleRef, int32_t);
extern int64_t IOReportStateGetResidency(IOReportSampleRef, int32_t);

static void str(CFStringRef s, char *out, size_t n) { out[0] = 0; if (s) CFStringGetCString(s, out, n, kCFStringEncodingUTF8); }
static double now(void) { static mach_timebase_info_data_t b; if (!b.denom) mach_timebase_info(&b); return (double)mach_absolute_time() * b.numer / b.denom / 1e9; }
static double battery(const char *key) {
    io_service_t s = IOServiceGetMatchingService(kIOMainPortDefault, IOServiceMatching("AppleSmartBattery"));
    if (!s) return -1;
    double v = -1;
    CFDictionaryRef t = IORegistryEntryCreateCFProperty(s, CFSTR("PowerTelemetryData"), NULL, 0);
    if (t) { CFStringRef k = CFStringCreateWithCString(NULL, key, kCFStringEncodingUTF8); CFNumberRef n = CFDictionaryGetValue(t, k); int64_t x; if (n && CFNumberGetValue(n, kCFNumberSInt64Type, &x)) v = (double)x; CFRelease(k); CFRelease(t); }
    IOObjectRelease(s);
    return v;
}
static double gpuUse(void) {
    io_iterator_t it; double v = -1;
    if (IOServiceGetMatchingServices(kIOMainPortDefault, IOServiceMatching("IOAccelerator"), &it)) return -1;
    io_service_t s;
    while ((s = IOIteratorNext(it))) {
        CFDictionaryRef p = IORegistryEntryCreateCFProperty(s, CFSTR("PerformanceStatistics"), NULL, 0);
        if (p) { CFNumberRef n = CFDictionaryGetValue(p, CFSTR("Device Utilization %")); int64_t x; if (n && CFNumberGetValue(n, kCFNumberSInt64Type, &x)) v = x; CFRelease(p); }
        IOObjectRelease(s);
    }
    IOObjectRelease(it);
    return v;
}
typedef struct { int pid; double energy, cpu; char kind[24]; } Proc;
// The kind of a Chromium process from its arguments.
static void kindOf(int pid, char *out) {
    int mib[3] = { CTL_KERN, KERN_PROCARGS2, pid }; size_t n = 0; strcpy(out, "browser");
    if (sysctl(mib, 3, NULL, &n, NULL, 0) || !n) return;
    char *b = malloc(n); if (sysctl(mib, 3, b, &n, NULL, 0)) { free(b); return; }
    for (size_t i = 0; i + 7 < n; i++) if (!memcmp(b + i, "--type=", 7)) { strlcpy(out, b + i + 7, 24); break; }
    if (!strcmp(out, "utility")) for (size_t i = 0; i + 40 < n; i++) if (!memcmp(b + i, "--utility-sub-type=", 19)) { char *p = strstr(b + i, "."); if (p) strlcpy(out, p + 1, 24); break; }
    free(b);
}
static int parentOf(int pid) { struct proc_bsdinfo i; return proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &i, sizeof i) == sizeof i ? (int)i.pbi_ppid : 0; }
static int tree(int root, Proc *out, int max) {
    static int pids[8192]; int n = proc_listallpids(pids, sizeof pids), k = 0;
    static mach_timebase_info_data_t tb; if (!tb.denom) mach_timebase_info(&tb);
    for (int i = 0; i < n && k < max; i++) {
        int p = pids[i], hops = 0; while (p > 1 && p != root && hops++ < 12) p = parentOf(p);
        if (p != root) continue;
        struct rusage_info_v6 r; if (proc_pid_rusage(pids[i], RUSAGE_INFO_V6, (rusage_info_t *)&r)) continue;
        out[k].pid = pids[i]; out[k].energy = r.ri_energy_nj / 1e9; out[k].cpu = (double)(r.ri_user_time + r.ri_system_time) * tb.numer / tb.denom / 1e9; k++;
    }
    return k;
}
int main(int argc, char **argv) {
    double seconds = argc > 1 ? atof(argv[1]) : 10;
    const char *label = argc > 2 ? argv[2] : "";
    CFMutableDictionaryRef want = IOReportCopyChannelsInGroup(CFSTR("Energy Model"), NULL, 0, 0, 0);
    CFMutableDictionaryRef gpu = IOReportCopyChannelsInGroup(CFSTR("GPU Stats"), CFSTR("GPU Performance States"), 0, 0, 0);
    if (gpu) IOReportMergeChannels(want, gpu, NULL);
    CFMutableDictionaryRef got = NULL;
    IOReportSubscriptionRef sub = IOReportCreateSubscription(NULL, want, &got, 0, NULL);
    if (!sub) { fprintf(stderr, "no IOReport subscription\n"); return 1; }
    int root = getenv("ROOT") ? atoi(getenv("ROOT")) : 0; static Proc before[256], after[256];
    int nb = root ? tree(root, before, 256) : 0;
    CFDictionaryRef a = IOReportCreateSamples(sub, got, NULL);
    double t0 = now(), load0 = battery("AccumulatedSystemLoad"), count0 = battery("SystemLoadAccumulatorCount");
    __block double use = 0; int uses = 0;
    while (now() - t0 < seconds) { usleep(250000); double u = gpuUse(); if (u >= 0) { use += u; uses++; } }
    CFDictionaryRef b = IOReportCreateSamples(sub, got, NULL);
    int na = root ? tree(root, after, 256) : 0;
    double t = now() - t0, load1 = battery("AccumulatedSystemLoad"), count1 = battery("SystemLoadAccumulatorCount");
    CFDictionaryRef d = IOReportCreateSamplesDelta(a, b, NULL);
    __block double cpuW = 0, gpuW = 0, dramW = 0, otherW = 0, active = 0, idle = 0; static char buffer[2048]; char *states = buffer;
    int all = getenv("ALL") != NULL;
    IOReportIterate(d, ^int(IOReportSampleRef c) {
        char g[128], s[128], n[128], u[32]; str(IOReportChannelGetGroup(c), g, 128); str(IOReportChannelGetSubGroup(c), s, 128); str(IOReportChannelGetChannelName(c), n, 128); str(IOReportChannelGetUnitLabel(c), u, 32);
        if (!strcmp(g, "Energy Model")) {
            double v = (double)IOReportSimpleGetIntegerValue(c, 0), j = strstr(u, "mJ") ? v / 1e3 : strstr(u, "uJ") ? v / 1e6 : strstr(u, "nJ") ? v / 1e9 : 0, w = j / t;
            if (all && w > 0.005) fprintf(stderr, "%-28s %8.3f W\n", n, w);
            if (!strcmp(n, "CPU Energy")) cpuW += w; else if (!strcmp(n, "GPU Energy")) gpuW += w; else if (!strncmp(n, "DRAM", 4)) dramW += w;
            else if (!strncmp(n, "GPU SRAM", 8) || !strncmp(n, "AMCC", 4) || !strncmp(n, "DCS", 3) || !strncmp(n, "DISP", 4) || !strncmp(n, "AVE", 3)) otherW += w;
        } else if (!strcmp(n, "GPUPH")) {
            int k = IOReportStateGetCount(c); double sum = 0;
            for (int i = 0; i < k; i++) sum += IOReportStateGetResidency(c, i);
            for (int i = 0; i < k; i++) { char q[32]; str(IOReportStateGetNameForIndex(c, i), q, 32); double r = IOReportStateGetResidency(c, i) / (sum ? sum : 1) * 100; if (!strcmp(q, "OFF") || !strcmp(q, "IDLE")) idle += r; else active += r; if (r >= 0.5) { char one[64]; snprintf(one, 64, "%s%s:%.0f", states[0] ? " " : "", q, r); strlcat(states, one, 2048); } }
        }
        return 0;
    });
    double system = count1 > count0 ? (load1 - load0) / (count1 - count0) / 1e3 : battery("SystemLoad") / 1e3;
    double procW = 0, procCpu = 0; char kinds[1024] = "";
    for (int i = 0; i < na; i++) {
        double e = after[i].energy, c = after[i].cpu;
        for (int j = 0; j < nb; j++) if (before[j].pid == after[i].pid) { e -= before[j].energy; c -= before[j].cpu; }
        procW += e / t; procCpu += c / t * 100;
        if (e / t > 0.03) { char one[96]; kindOf(after[i].pid, after[i].kind); snprintf(one, 96, "%s%s %.2fW %.0f%%", kinds[0] ? ", " : "", after[i].kind, e / t, c / t * 100); strlcat(kinds, one, sizeof kinds); }
    }
    printf("{\"label\":\"%s\",\"s\":%.1f,\"systemW\":%.1f,\"gpuW\":%.2f,\"cpuW\":%.2f,\"cpuPct\":%.0f,\"kinds\":\"%s\",\"gpuActive\":%.0f,\"gpuUse\":%.0f,\"states\":\"%s\"}\n", label, t, system, gpuW, procW, procCpu, kinds, active, uses ? use / uses : -1, states);
    return 0;
}
