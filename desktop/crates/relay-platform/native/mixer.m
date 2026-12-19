// Per-app volume on macOS 14.2+ with Core Audio process taps.
//
// An app at full volume is left alone. Turning one down taps its processes
// with "muted when tapped" (so macOS silences the original) and plays the
// tapped sound into the default output through a private aggregate device,
// scaled by the app's gain. Taps go away with Relay.

#import <AppKit/AppKit.h>
#import <CoreAudio/CoreAudio.h>
#import <CoreAudio/AudioHardwareTapping.h>
#import <CoreAudio/CATapDescription.h>
#include <dlfcn.h>
#include <stdatomic.h>

// Process taps exist from macOS 14.2. (Not @available: that needs a
// compiler-rt helper Rust's link step doesn't provide.)
static BOOL has_taps(void) {
    static BOOL yes;
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        yes = [[NSProcessInfo processInfo] isOperatingSystemAtLeastVersion:(NSOperatingSystemVersion){14, 2, 0}];
    });
    return yes;
}

static AudioObjectPropertyAddress addr(AudioObjectPropertySelector s) {
    return (AudioObjectPropertyAddress){s, kAudioObjectPropertyScopeGlobal, kAudioObjectPropertyElementMain};
}

static pid_t responsible(pid_t pid) {
    static pid_t (*fn)(pid_t) = NULL;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ fn = dlsym(RTLD_DEFAULT, "responsibility_get_pid_responsible_for_pid"); });
    pid_t r = fn ? fn(pid) : pid;
    return r > 0 ? r : pid;
}

// ---- TCC ("System Audio Recording") ----

typedef int (*PreflightFn)(CFStringRef, CFDictionaryRef);
typedef void (*RequestFn)(CFStringRef, CFDictionaryRef, void (^)(BOOL));

static void *tcc(void) {
    static void *h;
    static dispatch_once_t once;
    dispatch_once(&once, ^{ h = dlopen("/System/Library/PrivateFrameworks/TCC.framework/Versions/A/TCC", RTLD_NOW); });
    return h;
}

// 0 granted, 1 denied, 2 not asked yet.
static int audio_permission(void) {
    PreflightFn f = tcc() ? (PreflightFn)dlsym(tcc(), "TCCAccessPreflight") : NULL;
    if (!f) return 0;  // can't tell: assume yes
    int r = f(CFSTR("kTCCServiceAudioCapture"), NULL);
    return r == 0 ? 0 : (r == 1 ? 1 : 2);
}

static void request_audio_permission(void) {
    RequestFn f = tcc() ? (RequestFn)dlsym(tcc(), "TCCAccessRequest") : NULL;
    if (f) f(CFSTR("kTCCServiceAudioCapture"), NULL, ^(BOOL granted) { (void)granted; });
}

// ---- process objects ----

@interface RLProc : NSObject
@property AudioObjectID object;
@property pid_t app;
@property BOOL running;  // playing sound now
@property BOOL active;   // has audio I/O open (e.g. a paused player)
@end
@implementation RLProc
@end

static NSArray<RLProc *> *processes(void) API_AVAILABLE(macos(14.2)) {
    AudioObjectPropertyAddress a = addr(kAudioHardwarePropertyProcessObjectList);
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &a, 0, NULL, &size) != noErr || size == 0) return @[];
    UInt32 n = size / sizeof(AudioObjectID);
    AudioObjectID *ids = calloc(n, sizeof(AudioObjectID));
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &size, ids) != noErr) { free(ids); return @[]; }
    n = size / sizeof(AudioObjectID);
    NSMutableArray *out = [NSMutableArray array];
    pid_t me = getpid();
    for (UInt32 i = 0; i < n; i++) {
        pid_t pid = 0;
        UInt32 s = sizeof(pid);
        AudioObjectPropertyAddress pa = addr(kAudioProcessPropertyPID);
        if (AudioObjectGetPropertyData(ids[i], &pa, 0, NULL, &s, &pid) != noErr || pid <= 0 || pid == me) continue;
        UInt32 running = 0, active = 0;
        s = sizeof(running);
        AudioObjectPropertyAddress ra = addr(kAudioProcessPropertyIsRunningOutput);
        AudioObjectGetPropertyData(ids[i], &ra, 0, NULL, &s, &running);
        s = sizeof(active);
        AudioObjectPropertyAddress aa = addr(kAudioProcessPropertyIsRunning);
        AudioObjectGetPropertyData(ids[i], &aa, 0, NULL, &s, &active);
        RLProc *p = [RLProc new];
        p.object = ids[i];
        p.app = responsible(pid);
        p.running = running != 0;
        p.active = active != 0;
        if (p.app == me) continue;
        [out addObject:p];
    }
    free(ids);
    return out;
}

static NSString *default_output_uid(void) {
    AudioObjectPropertyAddress a = addr(kAudioHardwarePropertyDefaultOutputDevice);
    AudioObjectID dev = 0;
    UInt32 s = sizeof(dev);
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &a, 0, NULL, &s, &dev) != noErr || dev == 0) return nil;
    CFStringRef uid = NULL;
    s = sizeof(uid);
    AudioObjectPropertyAddress ua = addr(kAudioDevicePropertyDeviceUID);
    if (AudioObjectGetPropertyData(dev, &ua, 0, NULL, &s, &uid) != noErr || !uid) return nil;
    return (__bridge_transfer NSString *)uid;
}

// ---- one app's tap ----

typedef struct {
    _Atomic float gain;
} Gain;

@interface RLTap : NSObject
@property AudioObjectID tap;
@property AudioObjectID aggregate;
@property AudioDeviceIOProcID proc;
@property Gain *gain;
@property(copy) NSSet<NSNumber *> *objects;
@property(copy) NSString *output;
@end

@implementation RLTap
- (void)stop {
    if (self.aggregate) {
        if (self.proc) {
            AudioDeviceStop(self.aggregate, self.proc);
            AudioDeviceDestroyIOProcID(self.aggregate, self.proc);
        }
        AudioHardwareDestroyAggregateDevice(self.aggregate);
    }
    if (has_taps()) {
        if (self.tap) AudioHardwareDestroyProcessTap(self.tap);
    }
    self.tap = 0;
    self.aggregate = 0;
    self.proc = NULL;
}
- (void)dealloc {
    [self stop];
    free(self.gain);
}
@end

static NSString *start_tap(RLTap *t, NSSet<NSNumber *> *objects, NSString *output) API_AVAILABLE(macos(14.2)) {
    CATapDescription *desc = [[CATapDescription alloc] initStereoMixdownOfProcesses:objects.allObjects];
    desc.muteBehavior = CATapMutedWhenTapped;
    desc.privateTap = YES;
    desc.name = @"Relay app volume";
    AudioObjectID tap = 0;
    OSStatus st = AudioHardwareCreateProcessTap(desc, &tap);
    if (st != noErr) return [NSString stringWithFormat:@"Couldn't tap the app's sound (%d).", (int)st];
    t.tap = tap;

    NSDictionary *cfg = @{
        @kAudioAggregateDeviceUIDKey : [NSUUID UUID].UUIDString,
        @kAudioAggregateDeviceNameKey : @"Relay app volume",
        @kAudioAggregateDeviceIsPrivateKey : @YES,
        @kAudioAggregateDeviceMainSubDeviceKey : output,
        @kAudioAggregateDeviceSubDeviceListKey : @[ @{@kAudioSubDeviceUIDKey : output} ],
        @kAudioAggregateDeviceTapListKey : @[ @{@kAudioSubTapUIDKey : desc.UUID.UUIDString, @kAudioSubTapDriftCompensationKey : @YES} ],
        @kAudioAggregateDeviceTapAutoStartKey : @YES,
    };
    AudioObjectID agg = 0;
    st = AudioHardwareCreateAggregateDevice((__bridge CFDictionaryRef)cfg, &agg);
    if (st != noErr) { [t stop]; return [NSString stringWithFormat:@"Couldn't route the app's sound (%d).", (int)st]; }
    t.aggregate = agg;

    Gain *g = t.gain;
    AudioDeviceIOProcID proc = NULL;
    st = AudioDeviceCreateIOProcIDWithBlock(&proc, agg, NULL,
        ^(const AudioTimeStamp *now, const AudioBufferList *in, const AudioTimeStamp *inTime,
          AudioBufferList *out, const AudioTimeStamp *outTime) {
            (void)now; (void)inTime; (void)outTime;
            float gain = atomic_load_explicit(&g->gain, memory_order_relaxed);
            for (UInt32 o = 0; o < out->mNumberBuffers; o++) {
                AudioBuffer *ob = &out->mBuffers[o];
                float *dst = ob->mData;
                if (!dst) continue;
                UInt32 outCh = ob->mNumberChannels ? ob->mNumberChannels : 1;
                UInt32 frames = ob->mDataByteSize / (sizeof(float) * outCh);
                if (in->mNumberBuffers == 0) { memset(dst, 0, ob->mDataByteSize); continue; }
                const AudioBuffer *ib = &in->mBuffers[o < in->mNumberBuffers ? o : in->mNumberBuffers - 1];
                const float *src = ib->mData;
                UInt32 inCh = ib->mNumberChannels ? ib->mNumberChannels : 1;
                UInt32 inFrames = src ? ib->mDataByteSize / (sizeof(float) * inCh) : 0;
                for (UInt32 f = 0; f < frames; f++) {
                    for (UInt32 c = 0; c < outCh; c++) {
                        float v = 0;
                        if (f < inFrames && c < 2) v = src[f * inCh + (c < inCh ? c : inCh - 1)] * gain;
                        dst[f * outCh + c] = v;
                    }
                }
            }
        });
    if (st != noErr) { [t stop]; return [NSString stringWithFormat:@"Couldn't play the app's sound (%d).", (int)st]; }
    t.proc = proc;
    st = AudioDeviceStart(agg, proc);
    if (st != noErr) { [t stop]; return [NSString stringWithFormat:@"Couldn't start the app's sound (%d).", (int)st]; }
    t.objects = objects;
    t.output = output;
    return nil;
}

// ---- state ----

@interface RLLevel : NSObject
@property float level;
@property BOOL muted;
@end
@implementation RLLevel
@end

static NSMutableDictionary<NSNumber *, RLLevel *> *levels;   // app pid -> level
static NSMutableDictionary<NSNumber *, RLTap *> *taps;       // app pid -> tap
static NSMutableSet<NSNumber *> *heard;                      // apps that played sound
static NSLock *lock;

static void setup(void) {
    static dispatch_once_t once;
    dispatch_once(&once, ^{
        levels = [NSMutableDictionary dictionary];
        taps = [NSMutableDictionary dictionary];
        heard = [NSMutableSet set];
        lock = [NSLock new];
    });
}

static char *dup_str(NSString *s) { return s ? strdup(s.UTF8String) : NULL; }

// Brings the taps in line with the levels and the current processes.
// Caller holds the lock. Returns an error, if any.
static NSString *sync_taps(NSArray<RLProc *> *procs) API_AVAILABLE(macos(14.2)) {
    NSString *output = default_output_uid();
    NSString *err = nil;
    // Without the permission a tap is silent, and the app would go quiet.
    if (audio_permission() != 0) {
        for (RLTap *t in taps.allValues) [t stop];
        [taps removeAllObjects];
        return levels.count ? @"Allow Relay to record system audio (System Settings › Privacy & Security › Screen & System Audio Recording)." : nil;
    }
    NSMutableSet *wanted = [NSMutableSet set];
    for (NSNumber *app in levels) {
        RLLevel *l = levels[app];
        float gain = l.muted ? 0 : l.level;
        if (gain >= 0.999f) continue;
        NSMutableSet *objects = [NSMutableSet set];
        for (RLProc *p in procs) if (p.app == app.intValue) [objects addObject:@(p.object)];
        if (objects.count == 0 || !output) continue;
        [wanted addObject:app];
        RLTap *t = taps[app];
        if (t && t.tap && [t.objects isEqualToSet:objects] && [t.output isEqualToString:output]) {
            atomic_store(&t.gain->gain, gain);
            continue;
        }
        [t stop];
        if (!t) {
            t = [RLTap new];
            t.gain = calloc(1, sizeof(Gain));
            taps[app] = t;
        }
        atomic_store(&t.gain->gain, gain);
        NSString *e = start_tap(t, objects, output);
        if (e) err = e;
    }
    for (NSNumber *app in taps.allKeys) {
        if (![wanted containsObject:app]) {
            [taps[app] stop];
            [taps removeObjectForKey:app];
        }
    }
    return err;
}

static NSString *unsupported(void) {
    if (has_taps()) {
        int p = audio_permission();
        if (p == 1) return @"Allow Relay under System Settings › Privacy & Security › Screen & System Audio Recording, then try again.";
        return nil;
    }
    return @"Per-app volume needs macOS 14.2 or later.";
}

// JSON: {"supported":bool,"message":str,"apps":[{"pid","name","level","muted","playing"}]}
char *relay_mixer_list(void) {
    @autoreleasepool {
        setup();
        NSMutableDictionary *res = [NSMutableDictionary dictionary];
        NSMutableArray *apps = [NSMutableArray array];
        NSString *why = unsupported();
        res[@"supported"] = why == nil ? @YES : @NO;
        res[@"message"] = why ?: @"";
        res[@"apps"] = apps;
        if (has_taps()) {
            [lock lock];
            NSArray<RLProc *> *procs = processes();
            NSMutableDictionary<NSNumber *, NSNumber *> *playing = [NSMutableDictionary dictionary];
            for (RLProc *p in procs) {
                NSNumber *k = @(p.app);
                if (p.running || p.active) [heard addObject:k];
                if (p.running) playing[k] = @YES;
                else if (!playing[k]) playing[k] = @NO;
            }
            // A tapped app shows as running output only through our tap.
            for (NSNumber *k in taps) if (playing[k]) [heard addObject:k];
            NSString *err = sync_taps(procs);
            if (err && why == nil) res[@"message"] = err;
            for (NSNumber *k in playing) {
                RLLevel *l = levels[k];
                if (!playing[k].boolValue && ![heard containsObject:k] && !l) continue;
                NSRunningApplication *app = [NSRunningApplication runningApplicationWithProcessIdentifier:k.intValue];
                if (!app || app.activationPolicy == NSApplicationActivationPolicyProhibited) continue;
                [apps addObject:@{
                    @"pid" : k,
                    @"name" : app.localizedName ?: @"App",
                    @"level" : @(l ? l.level : 1.0f),
                    @"muted" : (l && l.muted) ? @YES : @NO,
                    @"playing" : playing[k],
                }];
            }
            // Forget apps that quit.
            for (NSNumber *k in levels.allKeys) if (!playing[k]) [levels removeObjectForKey:k];
            [lock unlock];
        }
        NSData *json = [NSJSONSerialization dataWithJSONObject:res options:0 error:nil];
        return dup_str([[NSString alloc] initWithData:json encoding:NSUTF8StringEncoding]);
    }
}

// Returns NULL on success, else an error message.
char *relay_mixer_set(int pid, float level, int muted) {
    @autoreleasepool {
        setup();
        NSString *why = unsupported();
        if (why) return dup_str(why);
        if (has_taps()) {
            if (audio_permission() == 2 && (muted || level < 0.999f)) request_audio_permission();
            [lock lock];
            RLLevel *l = levels[@(pid)] ?: [RLLevel new];
            l.level = fmaxf(0, fminf(1, level));
            l.muted = muted != 0;
            levels[@(pid)] = l;
            NSString *err = sync_taps(processes());
            [lock unlock];
            return dup_str(err);
        }
        return NULL;
    }
}

void relay_free(char *s) { free(s); }
