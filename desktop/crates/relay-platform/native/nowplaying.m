// Now-playing reader, loaded into /usr/bin/perl by Relay: since macOS 15.4
// MediaRemote only answers Apple-signed processes, and perl is one.
//
// relay_now_playing_run() prints one JSON line whenever what's playing
// changes (and on seeks), until stdin closes. Artwork is sent only when it
// changes, as a JPEG of at most 600 px, base64.

#import <AppKit/AppKit.h>
#import <ImageIO/ImageIO.h>
#include <dlfcn.h>
#include <poll.h>

typedef void (*InfoFn)(dispatch_queue_t, void (^)(NSDictionary *));
typedef void (*PidFn)(dispatch_queue_t, void (^)(int));
typedef void (*PlayingFn)(dispatch_queue_t, void (^)(BOOL));

static NSData *thumbnail(NSData *data) {
    CGImageSourceRef src = CGImageSourceCreateWithData((__bridge CFDataRef)data, NULL);
    if (!src) return nil;
    NSDictionary *opts = @{
        (id)kCGImageSourceCreateThumbnailFromImageAlways : @YES,
        (id)kCGImageSourceThumbnailMaxPixelSize : @600,
        (id)kCGImageSourceCreateThumbnailWithTransform : @YES,
    };
    CGImageRef img = CGImageSourceCreateThumbnailAtIndex(src, 0, (__bridge CFDictionaryRef)opts);
    CFRelease(src);
    if (!img) return nil;
    NSMutableData *out = [NSMutableData data];
    CGImageDestinationRef dst = CGImageDestinationCreateWithData((__bridge CFMutableDataRef)out, CFSTR("public.jpeg"), 1, NULL);
    if (dst) {
        CGImageDestinationAddImage(dst, img, (__bridge CFDictionaryRef) @{(id)kCGImageDestinationLossyCompressionQuality : @0.82});
        if (!CGImageDestinationFinalize(dst)) out = nil;
        CFRelease(dst);
    }
    CGImageRelease(img);
    return out;
}

static uint64_t fnv(NSData *d) {
    uint64_t h = 1469598103934665603ULL;
    const uint8_t *b = d.bytes;
    for (NSUInteger i = 0; i < d.length; i++) { h ^= b[i]; h *= 1099511628211ULL; }
    return h;
}

static void emit(NSDictionary *d) {
    NSData *json = [NSJSONSerialization dataWithJSONObject:d options:0 error:nil];
    if (!json) return;
    fwrite(json.bytes, 1, json.length, stdout);
    fputc('\n', stdout);
    fflush(stdout);
}

void relay_now_playing_run(void) {
    @autoreleasepool {
        void *h = dlopen("/System/Library/PrivateFrameworks/MediaRemote.framework/MediaRemote", RTLD_LAZY);
        InfoFn info = h ? (InfoFn)dlsym(h, "MRMediaRemoteGetNowPlayingInfo") : NULL;
        PidFn pidFn = h ? (PidFn)dlsym(h, "MRMediaRemoteGetNowPlayingApplicationPID") : NULL;
        PlayingFn playingFn = h ? (PlayingFn)dlsym(h, "MRMediaRemoteGetNowPlayingApplicationIsPlaying") : NULL;
        if (!info) { emit(@{@"error" : @"MediaRemote unavailable"}); return; }
        dispatch_queue_t q = dispatch_queue_create("relay.np", DISPATCH_QUEUE_SERIAL);

        __block NSString *lastKey = nil;
        __block NSString *lastArt = @"";
        __block double expectElapsed = 0, expectAt = 0, lastRate = 0;
        __block double lastEmit = 0;

        for (;;) {
            struct pollfd pfd = {0, POLLIN, 0};
            if (poll(&pfd, 1, 0) > 0) {
                char buf[64];
                if (read(0, buf, sizeof buf) <= 0) return;  // Relay went away
            }
            dispatch_semaphore_t sem = dispatch_semaphore_create(0);
            __block NSDictionary *d = nil;
            __block int pid = 0;
            __block BOOL playing = NO;
            info(q, ^(NSDictionary *x) { d = x; dispatch_semaphore_signal(sem); });
            dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, 2 * NSEC_PER_SEC));
            if (pidFn) {
                pidFn(q, ^(int p) { pid = p; dispatch_semaphore_signal(sem); });
                dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC));
            }
            if (playingFn) {
                playingFn(q, ^(BOOL p) { playing = p; dispatch_semaphore_signal(sem); });
                dispatch_semaphore_wait(sem, dispatch_time(DISPATCH_TIME_NOW, NSEC_PER_SEC));
            }
            @autoreleasepool {
                NSString *title = d[@"kMRMediaRemoteNowPlayingInfoTitle"] ?: @"";
                NSString *artist = d[@"kMRMediaRemoteNowPlayingInfoArtist"] ?: @"";
                NSString *album = d[@"kMRMediaRemoteNowPlayingInfoAlbum"] ?: @"";
                double duration = [d[@"kMRMediaRemoteNowPlayingInfoDuration"] doubleValue];
                double elapsed = [d[@"kMRMediaRemoteNowPlayingInfoElapsedTime"] doubleValue];
                double rate = [d[@"kMRMediaRemoteNowPlayingInfoPlaybackRate"] doubleValue];
                NSDate *stamp = d[@"kMRMediaRemoteNowPlayingInfoTimestamp"];
                double now = [NSDate date].timeIntervalSince1970;
                if ([stamp isKindOfClass:[NSDate class]] && rate > 0) elapsed += (now - stamp.timeIntervalSince1970) * rate;
                if (duration > 0 && elapsed > duration) elapsed = duration;
                if (d.count == 0) playing = NO;
                NSString *appName = @"";
                if (pid > 0) appName = [NSRunningApplication runningApplicationWithProcessIdentifier:pid].localizedName ?: @"";

                NSData *art = d[@"kMRMediaRemoteNowPlayingInfoArtworkData"];
                NSString *artId = @"";
                if ([art isKindOfClass:[NSData class]] && art.length) artId = [NSString stringWithFormat:@"%llx", fnv(art)];

                NSString *key = [NSString stringWithFormat:@"%@|%@|%@|%@|%d|%.1f|%@", title, artist, album, appName, playing, duration, artId];
                double expected = expectElapsed + (lastRate > 0 && playing ? (now - expectAt) * lastRate : 0);
                BOOL seeked = fabs(expected - elapsed) > 2.5;
                if (![key isEqualToString:lastKey] || seeked || now - lastEmit > 30) {
                    NSMutableDictionary *out = [@{
                        @"active" : (d.count > 0 && (title.length || artist.length)) ? @YES : @NO,
                        @"title" : title, @"artist" : artist, @"album" : album, @"app" : appName,
                        @"playing" : playing ? @YES : @NO, @"duration" : @(duration), @"elapsed" : @(elapsed),
                        @"artwork_id" : artId,
                    } mutableCopy];
                    if (artId.length && ![artId isEqualToString:lastArt]) {
                        NSData *jpg = thumbnail(art);
                        if (jpg) out[@"artwork"] = [jpg base64EncodedStringWithOptions:0];
                    }
                    lastArt = artId;
                    emit(out);
                    lastKey = key;
                    lastEmit = now;
                }
                expectElapsed = elapsed;
                expectAt = now;
                lastRate = playing ? (rate > 0 ? rate : 1) : 0;
            }
            usleep(1000 * 1000);
        }
    }
}
