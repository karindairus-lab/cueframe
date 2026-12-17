#import <AppKit/AppKit.h>
#import <AVFoundation/AVFoundation.h>
#import <AudioToolbox/AudioToolbox.h>
#import <CoreGraphics/CoreGraphics.h>
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <IOSurface/IOSurface.h>
#import <OpenGL/OpenGL.h>
#import <OpenGL/gl3.h>
#import <dlfcn.h>
#import <objc/runtime.h>
#import <pthread.h>
#import <stdint.h>
#import <stdlib.h>
#import <string.h>

void *lumora_begin_realtime_activity(void) {
    @autoreleasepool {
        pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);
        NSActivityOptions opts = NSActivityUserInitiated | NSActivityLatencyCritical;
        id token = [[NSProcessInfo processInfo] beginActivityWithOptions:opts
                                                                  reason:@"Lumora realtime render benchmark"];
        return (__bridge_retained void *)token;
    }
}

void lumora_end_realtime_activity(void *token) {
    @autoreleasepool {
        if (token) {
            id obj = (__bridge_transfer id)token;
            [[NSProcessInfo processInfo] endActivity:obj];
        }
    }
}

static _Thread_local BOOL headlessGL;

void *lumora_gl_open(int width,int height) {
    CGLPixelFormatAttribute attrs[] = {kCGLPFAOpenGLProfile,(CGLPixelFormatAttribute)kCGLOGLPVersion_3_2_Core,kCGLPFAAccelerated,0};
    CGLPixelFormatObj format=NULL;
    CGLContextObj ctx=NULL;
    GLint n=0;
    if(CGLChoosePixelFormat(attrs,&format,&n)!=kCGLNoError || !format) return NULL;
    CGLError err=CGLCreateContext(format,NULL,&ctx);
    CGLReleasePixelFormat(format);
    if(err!=kCGLNoError || !ctx) return NULL;
    if(CGLSetCurrentContext(ctx)!=kCGLNoError){ CGLReleaseContext(ctx);return NULL; }
    GLuint fbo,rb;
    glGenFramebuffers(1,&fbo);
    glBindFramebuffer(GL_FRAMEBUFFER,fbo);
    glGenRenderbuffers(1,&rb);
    glBindRenderbuffer(GL_RENDERBUFFER,rb);
    glRenderbufferStorage(GL_RENDERBUFFER,GL_RGBA8,width,height);
    glFramebufferRenderbuffer(GL_FRAMEBUFFER,GL_COLOR_ATTACHMENT0,GL_RENDERBUFFER,rb);
    if(glCheckFramebufferStatus(GL_FRAMEBUFFER)!=GL_FRAMEBUFFER_COMPLETE){
        CGLSetCurrentContext(NULL);CGLReleaseContext(ctx);return NULL;
    }
    headlessGL = YES;
    return ctx;
}
const void *lumora_gl_proc(const char *symbol){return dlsym(RTLD_DEFAULT,symbol);}
void lumora_gl_close(void *ctx){headlessGL = NO; CGLSetCurrentContext(NULL);CGLReleaseContext(ctx);}

@interface LumoraMovie : NSObject
@property(nonatomic,strong) AVAssetWriter *writer;
@property(nonatomic,strong) AVAssetWriterInputPixelBufferAdaptor *buffers;
@end
@implementation LumoraMovie
@end

void *lumora_movie_start(const char *path,int w,int h) {
    @autoreleasepool {
        NSURL *url=[NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        LumoraMovie *m=[LumoraMovie new];
        NSError *error=nil;
        m.writer=[[AVAssetWriter alloc] initWithURL:url fileType:AVFileTypeQuickTimeMovie error:&error];
        if(!m.writer){NSLog(@"%@",error);return NULL;}
        NSDictionary *settings=@{AVVideoCodecKey:AVVideoCodecTypeAppleProRes422, AVVideoWidthKey:@(w), AVVideoHeightKey:@(h)};
        AVAssetWriterInput *input=[AVAssetWriterInput assetWriterInputWithMediaType:AVMediaTypeVideo outputSettings:settings];
        if(![m.writer canAddInput:input])return NULL;
        [m.writer addInput:input];
        m.buffers=[AVAssetWriterInputPixelBufferAdaptor assetWriterInputPixelBufferAdaptorWithAssetWriterInput:input sourcePixelBufferAttributes:@{(id)kCVPixelBufferPixelFormatTypeKey:@(kCVPixelFormatType_32BGRA),(id)kCVPixelBufferWidthKey:@(w),(id)kCVPixelBufferHeightKey:@(h)}];
        if(![m.writer startWriting]){NSLog(@"%@",m.writer.error);return NULL;}
        [m.writer startSessionAtSourceTime:kCMTimeZero];
        return (__bridge_retained void *)m;
    }
}
int lumora_movie_frame(void *opaque,const unsigned char *rgba,int frame,int fps){
    @autoreleasepool{
        LumoraMovie *m=(__bridge LumoraMovie *)opaque;
        for(int i=0;!m.buffers.assetWriterInput.readyForMoreMediaData;i++){
            if(i>=30000||m.writer.status!=AVAssetWriterStatusWriting)return 0;
            [NSThread sleepForTimeInterval:0.001];
        }
        CVPixelBufferRef buf=NULL;
        if(!m.buffers.pixelBufferPool||CVPixelBufferPoolCreatePixelBuffer(NULL,m.buffers.pixelBufferPool,&buf)!=kCVReturnSuccess)return 0;
        if(CVPixelBufferLockBaseAddress(buf,0)!=kCVReturnSuccess){CVPixelBufferRelease(buf);return 0;}
        for(size_t y=0;y<CVPixelBufferGetHeight(buf);y++){
            unsigned char *dst=(unsigned char *)CVPixelBufferGetBaseAddress(buf)+y*CVPixelBufferGetBytesPerRow(buf);
            for(size_t x=0;x<CVPixelBufferGetWidth(buf);x++,rgba+=4,dst+=4){
                dst[0]=rgba[2];dst[1]=rgba[1];dst[2]=rgba[0];dst[3]=255;
            }
        }
        CVPixelBufferUnlockBaseAddress(buf,0);
        BOOL ok=[m.buffers appendPixelBuffer:buf withPresentationTime:CMTimeMake(frame,fps)];
        CVPixelBufferRelease(buf);
        if(!ok)NSLog(@"%@",m.writer.error);
        return ok;
    }
}
int lumora_movie_close(void *opaque,int count,int fps){
    @autoreleasepool{
        LumoraMovie *m=(__bridge_transfer LumoraMovie *)opaque;
        if(count==0){[m.writer cancelWriting];return 0;}
        [m.buffers.assetWriterInput markAsFinished];
        [m.writer endSessionAtSourceTime:CMTimeMake(count,fps)];
        dispatch_semaphore_t done=dispatch_semaphore_create(0);
        [m.writer finishWritingWithCompletionHandler:^{dispatch_semaphore_signal(done);}];
        if(dispatch_semaphore_wait(done,dispatch_time(DISPATCH_TIME_NOW,60*NSEC_PER_SEC)))return 0;
        if(m.writer.error)NSLog(@"%@",m.writer.error);
        return m.writer.status==AVAssetWriterStatusCompleted;
    }
}

#define LUMORA_MAX_VIDEO_STREAMS 4
static pthread_mutex_t g_video_stream_lock = PTHREAD_MUTEX_INITIALIZER;
static int g_video_stream_count = 0;

@interface LumoraVideoReader : NSObject
@property(nonatomic, strong) AVURLAsset *asset;
@property(nonatomic, strong) AVAssetTrack *track;
@property(nonatomic, strong) AVAssetReader *reader;
@property(nonatomic, strong) AVAssetReaderTrackOutput *output;
@property(nonatomic, assign) int width;
@property(nonatomic, assign) int height;
@property(nonatomic, assign) double duration;
@property(nonatomic, assign) double curPts;
@property(nonatomic, assign) double lastReqTime;
@property(nonatomic, assign) BOOL hasFrame;
@property(nonatomic, assign) int activeBuf;
@property(nonatomic, assign) uint64_t gen;
@property(nonatomic, assign) uint8_t *rgb0;
@property(nonatomic, assign) uint8_t *rgb1;
@end
@implementation LumoraVideoReader
- (void)dealloc {
    if (_reader) [_reader cancelReading];
    free(_rgb0);
    free(_rgb1);
}
@end

static BOOL lumora_reset_reader(LumoraVideoReader *vr, double startSec) {
    if (vr.reader) {
        [vr.reader cancelReading];
        vr.reader = nil;
        vr.output = nil;
    }
    NSError *err = nil;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:vr.asset error:&err];
    if (!reader) return NO;
    if (startSec > 0.0) {
        reader.timeRange = CMTimeRangeMake(CMTimeMakeWithSeconds(startSec, 600), kCMTimePositiveInfinity);
    }
    NSDictionary *attrs = @{
        (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
        (id)kCVPixelBufferWidthKey: @(vr.width),
        (id)kCVPixelBufferHeightKey: @(vr.height),
    };
    AVAssetReaderTrackOutput *out = [[AVAssetReaderTrackOutput alloc] initWithTrack:vr.track outputSettings:attrs];
    out.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:out]) return NO;
    [reader addOutput:out];
    if (![reader startReading]) return NO;
    vr.reader = reader;
    vr.output = out;
    vr.curPts = startSec - 1e-4;
    return YES;
}

static void lumora_copy_bgra_to_rgb(CVPixelBufferRef px, uint8_t *dstRgb, int w, int h) {
    if (CVPixelBufferLockBaseAddress(px, kCVPixelBufferLock_ReadOnly) != kCVReturnSuccess) return;
    size_t bpr = CVPixelBufferGetBytesPerRow(px);
    const uint8_t *base = (const uint8_t *)CVPixelBufferGetBaseAddress(px);
    for (int y = 0; y < h; y++) {
        const uint8_t *src = base + (size_t)y * bpr;
        uint8_t *dst = dstRgb + (size_t)y * (size_t)w * 3;
        for (int x = 0; x < w; x++, src += 4, dst += 3) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
        }
    }
    CVPixelBufferUnlockBaseAddress(px, kCVPixelBufferLock_ReadOnly);
}

void *lumora_video_open(const char *path, int max_w, int max_h, int *out_w, int *out_h, double *out_duration) {
    if (!path) return NULL;
    pthread_mutex_lock(&g_video_stream_lock);
    if (g_video_stream_count >= LUMORA_MAX_VIDEO_STREAMS) {
        pthread_mutex_unlock(&g_video_stream_lock);
        return NULL;
    }
    g_video_stream_count++;
    pthread_mutex_unlock(&g_video_stream_lock);

    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
        NSArray<AVAssetTrack *> *tracks = [asset tracksWithMediaType:AVMediaTypeVideo];
        AVAssetTrack *track = tracks.firstObject;
        if (!track) {
            pthread_mutex_lock(&g_video_stream_lock);
            g_video_stream_count--;
            pthread_mutex_unlock(&g_video_stream_lock);
            return NULL;
        }
        CGSize nat = track.naturalSize;
        CGAffineTransform tx = track.preferredTransform;
        CGSize rot = CGSizeApplyAffineTransform(nat, tx);
        double sw = fabs(rot.width) > 1.0 ? fabs(rot.width) : 512.0;
        double sh = fabs(rot.height) > 1.0 ? fabs(rot.height) : 288.0;
        double mw = max_w > 0 ? (double)max_w : 512.0;
        double mh = max_h > 0 ? (double)max_h : 288.0;
        double scale = fmin(1.0, fmin(mw / sw, mh / sh));
        int w = ((int)round(sw * scale)) & ~1;
        int h = ((int)round(sh * scale)) & ~1;
        if (w < 2) w = 2;
        if (h < 2) h = 2;

        double dur = CMTimeGetSeconds(asset.duration);
        if (!isfinite(dur) || dur <= 0.0) dur = 1.0;

        LumoraVideoReader *vr = [LumoraVideoReader new];
        vr.asset = asset;
        vr.track = track;
        vr.width = w;
        vr.height = h;
        vr.duration = dur;
        vr.curPts = -1.0;
        vr.lastReqTime = -1.0;
        vr.hasFrame = NO;
        vr.activeBuf = 0;
        vr.gen = 0;
        size_t bytes = (size_t)w * (size_t)h * 3;
        vr.rgb0 = (uint8_t *)calloc(1, bytes);
        vr.rgb1 = (uint8_t *)calloc(1, bytes);
        if (!vr.rgb0 || !vr.rgb1 || !lumora_reset_reader(vr, 0.0)) {
            pthread_mutex_lock(&g_video_stream_lock);
            g_video_stream_count--;
            pthread_mutex_unlock(&g_video_stream_lock);
            return NULL;
        }
        if (out_w) *out_w = w;
        if (out_h) *out_h = h;
        if (out_duration) *out_duration = dur;
        return (__bridge_retained void *)vr;
    }
}

const unsigned char *lumora_video_sample(void *opaque, double time_s, int loop, uint64_t *out_gen) {
    if (!opaque) return NULL;
    @autoreleasepool {
        LumoraVideoReader *vr = (__bridge LumoraVideoReader *)opaque;
        double dur = vr.duration;
        double t = time_s;
        if (loop) {
            t = fmod(t, dur);
            if (t < 0.0) t += dur;
        } else {
            if (t < 0.0) t = 0.0;
            if (t > dur) t = dur;
        }
        if (!vr.hasFrame || t + 0.05 < vr.lastReqTime) {
            lumora_reset_reader(vr, t);
        }
        vr.lastReqTime = t;
        int steps = 0;
        while (vr.reader && vr.reader.status == AVAssetReaderStatusReading && (!vr.hasFrame || vr.curPts < t) && steps < 24) {
            CMSampleBufferRef sb = [vr.output copyNextSampleBuffer];
            if (!sb) break;
            steps++;
            double pts = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb));
            CVImageBufferRef img = CMSampleBufferGetImageBuffer(sb);
            if (img) {
                int back = vr.activeBuf ^ 1;
                uint8_t *dst = back == 0 ? vr.rgb0 : vr.rgb1;
                lumora_copy_bgra_to_rgb(img, dst, vr.width, vr.height);
                vr.activeBuf = back;
                vr.hasFrame = YES;
                vr.curPts = isfinite(pts) ? pts : t;
                vr.gen++;
            }
            CFRelease(sb);
        }
        if (out_gen) *out_gen = vr.gen;
        return vr.activeBuf == 0 ? vr.rgb0 : vr.rgb1;
    }
}

void lumora_video_close(void *opaque) {
    if (!opaque) return;
    @autoreleasepool {
        LumoraVideoReader *vr = (__bridge_transfer LumoraVideoReader *)opaque;
        if (vr.reader) [vr.reader cancelReading];
        vr.reader = nil;
    }
    pthread_mutex_lock(&g_video_stream_lock);
    if (g_video_stream_count > 0) g_video_stream_count--;
    pthread_mutex_unlock(&g_video_stream_lock);
}

typedef struct {
    int width;
    int height;
    int count;
    double total_duration;
    double *end_times;
    uint8_t *frames_rgb;
} LumoraAnimImage;

static double lumora_cg_frame_delay(CGImageSourceRef src, size_t idx) {
    double delay = 0.1;
    CFDictionaryRef props = CGImageSourceCopyPropertiesAtIndex(src, idx, NULL);
    if (!props) return delay;
    const void *dicts[] = {
        kCGImagePropertyGIFDictionary,
        kCGImagePropertyPNGDictionary,
        kCGImagePropertyWebPDictionary,
    };
    const void *keys[] = {
        kCGImagePropertyGIFUnclampedDelayTime,
        kCGImagePropertyGIFDelayTime,
        kCGImagePropertyAPNGUnclampedDelayTime,
        kCGImagePropertyAPNGDelayTime,
        kCGImagePropertyWebPUnclampedDelayTime,
        kCGImagePropertyWebPDelayTime,
    };
    for (size_t d = 0; d < sizeof(dicts) / sizeof(dicts[0]); d++) {
        CFDictionaryRef sub = (CFDictionaryRef)CFDictionaryGetValue(props, dicts[d]);
        if (!sub) continue;
        for (size_t k = 0; k < sizeof(keys) / sizeof(keys[0]); k++) {
            CFNumberRef num = (CFNumberRef)CFDictionaryGetValue(sub, keys[k]);
            if (num) {
                double v = 0.0;
                if (CFNumberGetValue(num, kCFNumberDoubleType, &v) && v > 0.0) {
                    delay = v < 0.02 ? 0.02 : v;
                    CFRelease(props);
                    return delay;
                }
            }
        }
    }
    CFRelease(props);
    return delay;
}

void *lumora_anim_image_load(const char *path, int max_w, int max_h, int *out_w, int *out_h, int *out_count) {
    if (!path) return NULL;
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        CGImageSourceRef src = CGImageSourceCreateWithURL((__bridge CFURLRef)url, NULL);
        if (!src) return NULL;
        size_t count = CGImageSourceGetCount(src);
        if (count == 0) { CFRelease(src); return NULL; }
        if (count > 600) count = 600;

        CGImageRef first = CGImageSourceCreateImageAtIndex(src, 0, NULL);
        if (!first) { CFRelease(src); return NULL; }
        double sw = (double)CGImageGetWidth(first);
        double sh = (double)CGImageGetHeight(first);
        CGImageRelease(first);
        if (sw < 1.0 || sh < 1.0) { CFRelease(src); return NULL; }

        double mw = max_w > 0 ? (double)max_w : 512.0;
        double mh = max_h > 0 ? (double)max_h : 288.0;
        double scale = fmin(1.0, fmin(mw / sw, mh / sh));
        int w = (int)fmax(1.0, round(sw * scale));
        int h = (int)fmax(1.0, round(sh * scale));

        LumoraAnimImage *anim = (LumoraAnimImage *)calloc(1, sizeof(LumoraAnimImage));
        anim->width = w;
        anim->height = h;
        anim->count = (int)count;
        anim->end_times = (double *)calloc(count, sizeof(double));
        anim->frames_rgb = (uint8_t *)calloc(count * (size_t)w * (size_t)h * 3, 1);
        uint8_t *rgba = (uint8_t *)calloc((size_t)w * (size_t)h * 4, 1);
        CGColorSpaceRef cs = CGColorSpaceCreateDeviceRGB();
        CGContextRef ctx = CGBitmapContextCreate(rgba, (size_t)w, (size_t)h, 8, (size_t)w * 4, cs,
                                                 kCGImageAlphaPremultipliedLast | kCGBitmapByteOrder32Big);
        CGColorSpaceRelease(cs);

        double accum = 0.0;
        for (size_t i = 0; i < count; i++) {
            accum += lumora_cg_frame_delay(src, i);
            anim->end_times[i] = accum;
            CGImageRef img = CGImageSourceCreateImageAtIndex(src, i, NULL);
            if (img && ctx) {
                CGContextClearRect(ctx, CGRectMake(0, 0, w, h));
                CGContextDrawImage(ctx, CGRectMake(0, 0, w, h), img);
                uint8_t *dst = anim->frames_rgb + i * (size_t)w * (size_t)h * 3;
                for (int p = 0; p < w * h; p++) {
                    dst[p * 3 + 0] = rgba[p * 4 + 0];
                    dst[p * 3 + 1] = rgba[p * 4 + 1];
                    dst[p * 3 + 2] = rgba[p * 4 + 2];
                }
            }
            if (img) CGImageRelease(img);
        }
        anim->total_duration = accum > 0.0 ? accum : 0.1;
        if (ctx) CGContextRelease(ctx);
        free(rgba);
        CFRelease(src);

        if (out_w) *out_w = w;
        if (out_h) *out_h = h;
        if (out_count) *out_count = (int)count;
        return anim;
    }
}

const unsigned char *lumora_anim_image_frame(void *opaque, double time_s, int loop, uint64_t *out_idx) {
    if (!opaque) return NULL;
    LumoraAnimImage *anim = (LumoraAnimImage *)opaque;
    if (anim->count <= 0) return NULL;
    double t = time_s;
    if (loop) {
        t = fmod(t, anim->total_duration);
        if (t < 0.0) t += anim->total_duration;
    } else if (t < 0.0) {
        t = 0.0;
    } else if (t >= anim->total_duration) {
        int last = anim->count - 1;
        if (out_idx) *out_idx = (uint64_t)last;
        return anim->frames_rgb + (size_t)last * (size_t)anim->width * (size_t)anim->height * 3;
    }
    int idx = 0;
    while (idx + 1 < anim->count && t >= anim->end_times[idx]) idx++;
    if (out_idx) *out_idx = (uint64_t)idx;
    return anim->frames_rgb + (size_t)idx * (size_t)anim->width * (size_t)anim->height * 3;
}

void lumora_anim_image_free(void *opaque) {
    if (!opaque) return;
    LumoraAnimImage *anim = (LumoraAnimImage *)opaque;
    free(anim->end_times);
    free(anim->frames_rgb);
    free(anim);
}

// Syphon v002 announces identities over distributed notifications. The selected
// server sends its actual surface IDs and frame notifications over CFMessagePort.
@interface LumoraSyphonServer : NSObject
@property(nonatomic, copy) NSString *uuid, *name, *appName;
@property(nonatomic) IOSurfaceID surfaceID;
@property(nonatomic) uint64_t frame;
@end

static NSMutableDictionary<NSString *, LumoraSyphonServer *> *syphonServers;
static NSString *const announce = @"info.v002.Syphon.ServerAnnounce";
static NSString *const update = @"info.v002.Syphon.ServerUpdate";
static NSString *const retire = @"info.v002.Syphon.ServerRetire";

static IOSurfaceID syphonSurfaceID(id n) {
    if (![n isKindOfClass:NSNumber.class]) return 0;
    long long value = [n longLongValue];
    return value > 0 && value <= UINT32_MAX ? (IOSurfaceID)value : 0;
}

@implementation LumoraSyphonServer
- (NSString *)label {
    if (!_name.length) return _appName.length ? _appName : _uuid;
    return _appName.length ? [NSString stringWithFormat:@"%@ · %@", _appName, _name] : _name;
}
+ (void)notice:(NSNotification *)note {
    NSDictionary *info = note.userInfo;
    NSString *uuid = info[@"SyphonServerDescriptionUUIDKey"] ?: info[@"uuid"] ?: note.object;
    if (![uuid isKindOfClass:NSString.class] || !uuid.length || uuid.length > 255) return;
    @synchronized (syphonServers) {
        if ([note.name isEqual:retire]) {
            [syphonServers removeObjectForKey:uuid];
            return;
        }
        LumoraSyphonServer *s = syphonServers[uuid] ?: [self new];
        s.uuid = uuid;
        NSString *name = info[@"SyphonServerDescriptionNameKey"] ?: info[@"name"];
        NSString *app = info[@"SyphonServerDescriptionAppNameKey"] ?: info[@"appName"];
        if ([name isKindOfClass:NSString.class]) s.name = name;
        if ([app isKindOfClass:NSString.class]) s.appName = app;
        id surface = info[@"surfaceID"] ?: info[@"IOSurfaceID"] ?: info[@"SyphonServerDescriptionSurfaceIDKey"];
        if (surface) s.surfaceID = syphonSurfaceID(surface);
        syphonServers[uuid] = s;
    }
}
@end

static void discoverSyphon(BOOL refresh) {
    static dispatch_once_t once;
    __block BOOL request = refresh;
    NSDistributedNotificationCenter *center = NSDistributedNotificationCenter.defaultCenter;
    dispatch_once(&once, ^{
        syphonServers = [NSMutableDictionary new];
        for (NSString *event in @[announce, update, retire]) {
            [center addObserver:LumoraSyphonServer.class selector:@selector(notice:) name:event object:nil
             suspensionBehavior:NSNotificationSuspensionBehaviorDeliverImmediately];
        }
        request = YES;
    });
    if (request) {
        [center postNotificationName:@"info.v002.Syphon.ServerAnnounceRequest" object:nil userInfo:nil deliverImmediately:YES];
    }
}

void lumora_syphon_list_servers(int refresh, void (*callback)(void *, const char *), void *context) {
    @autoreleasepool {
        discoverSyphon(refresh != 0);
        if (!callback) return;
        @synchronized (syphonServers) {
            for (LumoraSyphonServer *s in syphonServers.allValues) {
                const char *label = s.label.UTF8String;
                if (label) callback(context, label);
            }
        }
    }
}

static CFDataRef syphonMessage(CFMessagePortRef port, SInt32 type, CFDataRef data, void *info) {
    (void)port;
    @autoreleasepool {
        LumoraSyphonServer *s = (__bridge LumoraSyphonServer *)info;
        NSNumber *surface = nil;
        if (type == 2 && data && CFDataGetLength(data) <= 4096) {
            surface = [NSKeyedUnarchiver unarchivedObjectOfClass:NSNumber.class
                                                        fromData:(__bridge NSData *)data error:NULL];
        }
        @synchronized (syphonServers) {
            if (syphonServers[s.uuid] != s) return NULL;
            if (type == 1) s.frame++;
            if (type == 2) s.surfaceID = syphonSurfaceID(surface);
            if (type == 3) [syphonServers removeObjectForKey:s.uuid];
        }
    }
    return NULL;
}

@interface LumoraSyphonClient : NSObject {
    CFMessagePortRef _inbox, _remote;
    NSData *_subscription;
    LumoraSyphonServer *_server;
    CFAbsoluteTime _retry;
}
@property(nonatomic, copy) NSString *name;
@property(nonatomic) IOSurfaceID directID, lastID;
@property(nonatomic) uint32_t seed;
@property(nonatomic) uint64_t frame, gen;
@property(nonatomic) int width, height;
@property(nonatomic, strong) NSMutableData *rgb;
@end

@implementation LumoraSyphonClient
- (BOOL)send:(SInt32)type {
    return CFMessagePortSendRequest(_remote, type, (__bridge CFDataRef)_subscription,
                                    0, 0, NULL, NULL) == kCFMessagePortSuccess;
}
- (void)disconnect {
    if (_remote) {
        if (_subscription) {
            [self send:3]; // Unsubscribe from frames, then server info.
            [self send:2];
        }
        CFRelease(_remote);
        _remote = NULL;
    }
    if (_inbox) {
        CFMessagePortInvalidate(_inbox);
        CFRelease(_inbox);
        _inbox = NULL;
    }
    _subscription = nil;
    _server = nil;
    _lastID = 0;
}
- (void)dealloc { [self disconnect]; }
- (void)connect:(LumoraSyphonServer *)server {
    _server = server;
    if (![server.uuid hasPrefix:@"info.v002.Syphon."]) return;
    _remote = CFMessagePortCreateRemote(NULL, (__bridge CFStringRef)server.uuid);
    if (!_remote) return;
    NSString *client = [@"info.v002.Syphon." stringByAppendingString:NSUUID.UUID.UUIDString];
    CFMessagePortContext ctx = {0, (__bridge void *)server, CFRetain, CFRelease, NULL};
    _inbox = CFMessagePortCreateLocal(NULL, (__bridge CFStringRef)client, syphonMessage, &ctx, NULL);
    if (_inbox) {
        CFMessagePortSetDispatchQueue(_inbox, dispatch_queue_create("lumora.syphon", DISPATCH_QUEUE_SERIAL));
        _subscription = [NSKeyedArchiver archivedDataWithRootObject:client requiringSecureCoding:YES error:NULL];
        if (_subscription && [self send:0] && [self send:1]) return;
    }
    [self disconnect];
}
- (IOSurfaceID)resolve:(uint64_t *)frame {
    if (_directID) return _directID;
    @synchronized (syphonServers) {
        if (_remote && !CFMessagePortIsValid(_remote) && syphonServers[_server.uuid] == _server) {
            [syphonServers removeObjectForKey:_server.uuid];
        }
        if (_server && _server != syphonServers[_server.uuid]) {
            [self disconnect];
            _retry = 0;
        }
        if (!_server || (!_remote && !_server.surfaceID && CFAbsoluteTimeGetCurrent() >= _retry)) {
            for (LumoraSyphonServer *s in syphonServers.allValues) {
                if ([s.name isEqual:_name] || [s.uuid isEqual:_name] || [s.label isEqual:_name]) {
                    _retry = CFAbsoluteTimeGetCurrent() + 1.;
                    [self connect:s];
                    break;
                }
            }
        }
        *frame = _server.frame;
        return _server.surfaceID;
    }
}
@end

void *lumora_syphon_open(const char *server_name) {
    if (!server_name || !*server_name) return NULL;
    @autoreleasepool {
        LumoraSyphonClient *c = [LumoraSyphonClient new];
        if (strncmp(server_name, "iosurface:", 10) == 0) {
            const char *digits = server_name + 10;
            if (!*digits || digits[strspn(digits, "0123456789")]) return NULL;
            unsigned long long n = strtoull(digits, NULL, 10);
            if (!n || n > UINT32_MAX) return NULL;
            c.directID = (IOSurfaceID)n;
        } else {
            c.name = [NSString stringWithUTF8String:server_name];
            if (!c.name.length) return NULL;
            discoverSyphon(NO);
            uint64_t frame = 0;
            // CLI renders have no AppKit event loop to deliver the first announcement.
            CFAbsoluteTime deadline = headlessGL ? CFAbsoluteTimeGetCurrent() + 0.15 : 0;
            while (![c resolve:&frame] && headlessGL && CFAbsoluteTimeGetCurrent() < deadline) {
                CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.002, true);
            }
        }
        return (__bridge_retained void *)c;
    }
}

const unsigned char *lumora_syphon_sample_rgb(void *handle, int max_w, int max_h,
                                              int *out_w, int *out_h, uint64_t *out_gen) {
    if (!handle || max_w <= 0 || max_h <= 0) return NULL;
    @autoreleasepool {
        LumoraSyphonClient *c = (__bridge LumoraSyphonClient *)handle;
        if (headlessGL && !c.directID) CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0., true);
        uint64_t frame = 0;
        IOSurfaceID sid = [c resolve:&frame];
        if (!sid) return NULL;
        IOSurfaceRef surface = IOSurfaceLookup(sid);
        if (!surface) return NULL;
        size_t sw = IOSurfaceGetWidth(surface), sh = IOSurfaceGetHeight(surface);
        size_t stride = IOSurfaceGetBytesPerRow(surface);
        OSType fmt = IOSurfaceGetPixelFormat(surface);
        uint32_t seed = 0;
        if (!sw || !sh || sw > stride / 4 || sh > IOSurfaceGetAllocSize(surface) / stride ||
            IOSurfaceGetBytesPerElement(surface) != 4 ||
            (fmt != kCVPixelFormatType_32BGRA && fmt != kCVPixelFormatType_32RGBA) ||
            IOSurfaceLock(surface, kIOSurfaceLockReadOnly, &seed) != KERN_SUCCESS) {
            CFRelease(surface);
            return NULL;
        }
        const uint8_t *base = IOSurfaceGetBaseAddress(surface);
        double scale = fmin(1., fmin((double)MIN(max_w, 512) / sw, (double)MIN(max_h, 288) / sh));
        int w = MAX(1, (int)round(sw * scale)), h = MAX(1, (int)round(sh * scale));
        if (base && (sid != c.lastID || seed != c.seed || frame != c.frame || w != c.width || h != c.height)) {
            if (!c.rgb) c.rgb = [NSMutableData new];
            c.rgb.length = (size_t)w * h * 3;
            uint8_t *dst = c.rgb.mutableBytes;
            int red = fmt == kCVPixelFormatType_32BGRA ? 2 : 0;
            for (int y = 0; y < h; y++) {
                const uint8_t *row = base + ((size_t)y * sh / h) * stride;
                for (int x = 0; x < w; x++, dst += 3) {
                    const uint8_t *pixel = row + ((size_t)x * sw / w) * 4;
                    dst[0] = pixel[red];
                    dst[1] = pixel[1];
                    dst[2] = pixel[2 - red];
                }
            }
            c.width = w; c.height = h;
            c.lastID = sid; c.seed = seed; c.frame = frame;
            c.gen++;
        }
        kern_return_t status = IOSurfaceUnlock(surface, kIOSurfaceLockReadOnly, NULL);
        CFRelease(surface);
        if (!base || status != KERN_SUCCESS) return NULL;
        if (out_w) *out_w = w;
        if (out_h) *out_h = h;
        if (out_gen) *out_gen = c.gen;
        return c.rgb.bytes;
    }
}

void lumora_syphon_close(void *handle) {
    @autoreleasepool {
        if (handle) CFRelease(handle);
    }
}

// Exercise both pixel orders and deliberately padded rows with a real producer lock.
int lumora_test_iosurface_fill(IOSurfaceRef surface, int reverse) {
    if (!surface || IOSurfaceLock(surface, 0, NULL) != KERN_SUCCESS) return 0;
    size_t w = IOSurfaceGetWidth(surface), h = IOSurfaceGetHeight(surface);
    size_t stride = IOSurfaceGetBytesPerRow(surface);
    uint8_t *base = IOSurfaceGetBaseAddress(surface);
    int red = IOSurfaceGetPixelFormat(surface) == kCVPixelFormatType_32BGRA ? 2 : 0;
    for (size_t y = 0; base && y < h; y++) {
        uint8_t *px = base + y * stride;
        for (size_t x = 0; x < w; x++, px += 4) {
            px[red] = ((x < w / 2) != (reverse != 0)) ? 255 : 0;
            px[1] = 0;
            px[2 - red] = 255 - px[red];
            px[3] = 255;
        }
    }
    return IOSurfaceUnlock(surface, 0, NULL) == KERN_SUCCESS && base != NULL;
}

IOSurfaceRef lumora_test_iosurface_create(int rgba, IOSurfaceID *out_id) {
    @autoreleasepool {
        NSDictionary *attrs = @{
            (id)kIOSurfaceWidth: @1024, (id)kIOSurfaceHeight: @576,
            (id)kIOSurfaceBytesPerElement: @4, (id)kIOSurfaceBytesPerRow: @4160,
            (id)kIOSurfacePixelFormat: @(rgba ? kCVPixelFormatType_32RGBA : kCVPixelFormatType_32BGRA),
            (id)kIOSurfaceIsGlobal: @YES
        };
        IOSurfaceRef surface = IOSurfaceCreate((__bridge CFDictionaryRef)attrs);
        if (!surface) return NULL;
        if (!lumora_test_iosurface_fill(surface, 0)) { CFRelease(surface); return NULL; }
        *out_id = IOSurfaceGetID(surface);
        return surface;
    }
}

void lumora_test_iosurface_release(IOSurfaceRef surface) {
    if (surface) CFRelease(surface);
}

// Fixed read sizes keep the resampler phase stable across repeated audio-only imports.
static NSData *readMonoAudio(NSURL *url, size_t maxBytes) {
    ExtAudioFileRef file = NULL;
    if (ExtAudioFileOpenURL((__bridge CFURLRef)url, &file) != noErr) return nil;
    AudioStreamBasicDescription fmt = {
        .mSampleRate = 11025., .mFormatID = kAudioFormatLinearPCM,
        .mFormatFlags = kAudioFormatFlagsNativeFloatPacked, .mChannelsPerFrame = 1,
        .mBitsPerChannel = 32, .mBytesPerFrame = 4, .mFramesPerPacket = 1, .mBytesPerPacket = 4
    };
    OSStatus status = ExtAudioFileSetProperty(file, kExtAudioFileProperty_ClientDataFormat, sizeof(fmt), &fmt);
    NSMutableData *pcm = [NSMutableData data];
    float block[4096];
    while (status == noErr && pcm.length < maxBytes) {
        UInt32 count = 4096;
        AudioBufferList buffers = { .mNumberBuffers = 1, .mBuffers = {{1, sizeof(block), block}} };
        status = ExtAudioFileRead(file, &count, &buffers);
        if (status != noErr || !count) break;
        [pcm appendBytes:block length:MIN((size_t)count * sizeof(float), maxBytes - pcm.length)];
    }
    ExtAudioFileDispose(file);
    return status == noErr && pcm.length ? pcm : nil;
}

static NSData *readAssetAudio(AVURLAsset *asset, AVAssetTrack *track, int max_seconds, size_t max_bytes) {
    NSError *err = nil;
    AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&err];
    if (!reader) return nil;

    if (max_seconds > 0) {
        reader.timeRange = CMTimeRangeMake(kCMTimeZero, CMTimeMakeWithSeconds((double)max_seconds, 600));
    }

    NSDictionary *settings = @{
        AVFormatIDKey: @(kAudioFormatLinearPCM),
        AVSampleRateKey: @(11025.0),
        AVNumberOfChannelsKey: @(1),
        AVLinearPCMBitDepthKey: @(32),
        AVLinearPCMIsFloatKey: @YES,
        AVLinearPCMIsBigEndianKey: @NO,
        AVLinearPCMIsNonInterleaved: @NO,
    };
    AVAssetReaderTrackOutput *output = [[AVAssetReaderTrackOutput alloc] initWithTrack:track outputSettings:settings];
    output.alwaysCopiesSampleData = NO;
    if (![reader canAddOutput:output]) return nil;
    [reader addOutput:output];
    if (![reader startReading]) return nil;

    NSMutableData *pcm = [NSMutableData data];
    while (reader.status == AVAssetReaderStatusReading) {
        CMSampleBufferRef sb = [output copyNextSampleBuffer];
        if (!sb) break;
        CMBlockBufferRef block = CMSampleBufferGetDataBuffer(sb);
        if (block) {
            size_t take = MIN(CMBlockBufferGetDataLength(block), max_bytes - pcm.length);
            size_t offset = pcm.length;
            [pcm increaseLengthBy:take];
            if (take && CMBlockBufferCopyDataBytes(block, 0, take, (uint8_t *)pcm.mutableBytes + offset) != noErr) {
                CFRelease(sb);
                [reader cancelReading];
                return nil;
            }
        }
        CFRelease(sb);
        if (pcm.length >= max_bytes) {
            [reader cancelReading];
            break;
        }
    }

    return reader.status == AVAssetReaderStatusFailed ? nil : pcm;
}

int lumora_audio_extract_pcm(const char *path, int max_seconds, float **out_samples, size_t *out_count) {
    if (out_samples) *out_samples = NULL;
    if (out_count) *out_count = 0;
    if (!path || !out_samples || !out_count) return 0;

    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
        NSArray<AVAssetTrack *> *tracks = [asset tracksWithMediaType:AVMediaTypeAudio];
        AVAssetTrack *track = tracks.firstObject;
        if (!track) return 0;

        size_t limit = max_seconds > 0 ? (size_t)max_seconds * 11025 * sizeof(float) : SIZE_MAX;
        NSData *pcm = nil;
        if (![asset tracksWithMediaType:AVMediaTypeVideo].count) pcm = readMonoAudio(url, limit);
        if (!pcm) pcm = readAssetAudio(asset, track, max_seconds, limit);
        size_t count = pcm.length / sizeof(float);
        if (count == 0) return 0;
        size_t bytes = count * sizeof(float);
        float *buf = (float *)malloc(bytes);
        if (!buf) return 0;
        memcpy(buf, pcm.bytes, bytes);
        *out_samples = buf;
        *out_count = count;
        return 1;
    }
}

void lumora_audio_free_pcm(float *samples) {
    free(samples);
}

int lumora_video_extract_thumbs(const char *path, int sample_fps, int max_seconds, uint8_t **out_rgb, int *out_frames, double *out_duration) {
    if (out_rgb) *out_rgb = NULL;
    if (out_frames) *out_frames = 0;
    if (out_duration) *out_duration = 0.0;
    if (!path || !out_rgb || !out_frames) return 0;

    @autoreleasepool {
        int fps = sample_fps > 0 ? sample_fps : 5;
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVURLAsset *asset = [AVURLAsset URLAssetWithURL:url options:@{AVURLAssetPreferPreciseDurationAndTimingKey: @YES}];
        NSArray<AVAssetTrack *> *tracks = [asset tracksWithMediaType:AVMediaTypeVideo];
        AVAssetTrack *track = tracks.firstObject;
        if (!track) return 0;

        double dur = CMTimeGetSeconds(asset.duration);
        if (!isfinite(dur) || dur <= 0.0) dur = 1.0;
        if (out_duration) *out_duration = dur;

        NSError *err = nil;
        AVAssetReader *reader = [[AVAssetReader alloc] initWithAsset:asset error:&err];
        if (!reader) return 0;
        if (max_seconds > 0) {
            reader.timeRange = CMTimeRangeMake(kCMTimeZero, CMTimeMakeWithSeconds((double)max_seconds, 600));
        }

        const int w = 32;
        const int h = 18;
        const size_t frame_bytes = (size_t)w * (size_t)h * 3;
        NSDictionary *attrs = @{
            (id)kCVPixelBufferPixelFormatTypeKey: @(kCVPixelFormatType_32BGRA),
            (id)kCVPixelBufferWidthKey: @(w),
            (id)kCVPixelBufferHeightKey: @(h),
        };
        AVAssetReaderTrackOutput *output = [[AVAssetReaderTrackOutput alloc] initWithTrack:track outputSettings:attrs];
        output.alwaysCopiesSampleData = NO;
        if (![reader canAddOutput:output]) return 0;
        [reader addOutput:output];
        if (![reader startReading]) return 0;

        int max_frames = max_seconds > 0 ? max_seconds * fps : 1800 * fps;
        double step = 1.0 / (double)fps;
        double next_pts = 0.0;
        int frames = 0;
        uint8_t tmp[32 * 18 * 3];
        NSMutableData *rgb_data = [NSMutableData data];

        while (reader.status == AVAssetReaderStatusReading && frames < max_frames) {
            CMSampleBufferRef sb = [output copyNextSampleBuffer];
            if (!sb) break;
            double pts = CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(sb));
            if (!isfinite(pts)) pts = next_pts;
            CVImageBufferRef img = CMSampleBufferGetImageBuffer(sb);
            if (img && (frames == 0 || pts >= next_pts - 1e-4)) {
                lumora_copy_bgra_to_rgb(img, tmp, w, h);
                do {
                    [rgb_data appendBytes:tmp length:frame_bytes];
                    frames++;
                    next_pts += step;
                } while (next_pts <= pts + 1e-4 && frames < max_frames);
            }
            CFRelease(sb);
        }

        if (frames == 0) return 0;
        size_t total_bytes = (size_t)frames * frame_bytes;
        uint8_t *buf = (uint8_t *)malloc(total_bytes);
        if (!buf) return 0;
        memcpy(buf, rgb_data.bytes, total_bytes);
        *out_rgb = buf;
        *out_frames = frames;
        return 1;
    }
}

void lumora_video_free_thumbs(uint8_t *rgb) {
    free(rgb);
}

@interface LumoraAudioPlayer : NSObject
@property(nonatomic, strong) AVPlayer *player;
@end
@implementation LumoraAudioPlayer
- (void)dealloc {
    if (_player) {
        [_player pause];
        _player = nil;
    }
}
@end

void *lumora_audio_player_open(const char *path, double offset_s) {
    if (!path) return NULL;
    @autoreleasepool {
        NSURL *url = [NSURL fileURLWithFileSystemRepresentation:path isDirectory:NO relativeToURL:nil];
        AVPlayerItem *item = [AVPlayerItem playerItemWithURL:url];
        if (!item) return NULL;
        AVPlayer *player = [AVPlayer playerWithPlayerItem:item];
        if (!player) return NULL;
        player.actionAtItemEnd = AVPlayerActionAtItemEndPause;
        if (offset_s > 0.0) {
            [player seekToTime:CMTimeMakeWithSeconds(offset_s, 600)
               toleranceBefore:kCMTimeZero
                toleranceAfter:kCMTimeZero];
        }
        [player play];
        LumoraAudioPlayer *wrap = [LumoraAudioPlayer new];
        wrap.player = player;
        return (__bridge_retained void *)wrap;
    }
}

double lumora_audio_player_time(void *handle) {
    if (!handle) return 0.0;
    @autoreleasepool {
        LumoraAudioPlayer *wrap = (__bridge LumoraAudioPlayer *)handle;
        if (!wrap.player) return 0.0;
        double t = CMTimeGetSeconds(wrap.player.currentTime);
        return (isfinite(t) && t >= 0.0) ? t : 0.0;
    }
}

int lumora_audio_player_playing(void *handle) {
    if (!handle) return 0;
    @autoreleasepool {
        LumoraAudioPlayer *wrap = (__bridge LumoraAudioPlayer *)handle;
        if (!wrap.player) return 0;
        AVPlayerItem *item = wrap.player.currentItem;
        if (wrap.player.status == AVPlayerStatusFailed || item.status == AVPlayerItemStatusFailed) return -1;
        if (item.status != AVPlayerItemStatusReadyToPlay) return 0;
        if (wrap.player.timeControlStatus == AVPlayerTimeControlStatusPlaying) return 1;
        double end = CMTimeGetSeconds(item.duration);
        double pos = CMTimeGetSeconds(wrap.player.currentTime);
        return isfinite(end) && end > 0 && pos >= end - 0.005 ? 2 : 0;
    }
}

void lumora_audio_player_close(void *handle) {
    if (!handle) return;
    @autoreleasepool {
        LumoraAudioPlayer *wrap = (__bridge_transfer LumoraAudioPlayer *)handle;
        if (wrap.player) {
            [wrap.player pause];
            wrap.player = nil;
        }
    }
}

// 1 = granted, 0 = awaiting an explicit user decision, -1 = blocked.
int cf_audio_permission(int request) {
    AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
    if (status == AVAuthorizationStatusAuthorized) return 1;
    if (status != AVAuthorizationStatusNotDetermined) return -1;
    if (request) {
        [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
            (void)granted;
        }];
    }
    return 0;
}

typedef void (*LumoraOpenWakeFn)(void);

static pthread_mutex_t g_open_lock = PTHREAD_MUTEX_INITIALIZER;
static NSMutableArray<NSString *> *g_open_paths = nil;
static LumoraOpenWakeFn g_open_wake = NULL;
static BOOL g_open_observer_installed = NO;

static void lumora_enqueue_open_path(NSString *path) {
    if (!path || path.length == 0) return;
    LumoraOpenWakeFn wake = NULL;
    pthread_mutex_lock(&g_open_lock);
    if (!g_open_paths) g_open_paths = [NSMutableArray array];
    [g_open_paths addObject:[path copy]];
    wake = g_open_wake;
    pthread_mutex_unlock(&g_open_lock);
    if (wake) wake();
}

static void lumora_app_open_urls(id self, SEL _cmd, NSApplication *app, NSArray<NSURL *> *urls) {
    (void)self;
    (void)_cmd;
    @autoreleasepool {
        for (NSURL *url in urls) {
            if (url.isFileURL && url.path.length > 0) {
                lumora_enqueue_open_path(url.path);
            }
        }
        [app activateIgnoringOtherApps:YES];
    }
}

static void lumora_app_open_files(id self, SEL _cmd, NSApplication *app, NSArray<NSString *> *filenames) {
    (void)self;
    (void)_cmd;
    @autoreleasepool {
        for (NSString *path in filenames) {
            if (path.length > 0) {
                lumora_enqueue_open_path(path);
            }
        }
        [app replyToOpenOrPrint:NSApplicationDelegateReplySuccess];
        [app activateIgnoringOtherApps:YES];
    }
}

static BOOL lumora_app_open_file(id self, SEL _cmd, NSApplication *app, NSString *filename) {
    (void)self;
    (void)_cmd;
    @autoreleasepool {
        if (filename.length > 0) {
            lumora_enqueue_open_path(filename);
        }
        [app activateIgnoringOtherApps:YES];
        return YES;
    }
}

static void lumora_attach_delegate_open_handlers(void) {
    @autoreleasepool {
        NSApplication *app = NSApp;
        if (!app) return;
        id delegate = [app delegate];
        if (!delegate) return;
        Class cls = object_getClass(delegate);
        if (!cls) return;
        BOOL added = NO;
        if (class_addMethod(cls, @selector(application:openURLs:), (IMP)lumora_app_open_urls, "v@:@@")) {
            added = YES;
        }
        if (class_addMethod(cls, @selector(application:openFiles:), (IMP)lumora_app_open_files, "v@:@@")) {
            added = YES;
        }
        if (class_addMethod(cls, @selector(application:openFile:), (IMP)lumora_app_open_file, "B@:@@")) {
            added = YES;
        }
        if (added) {
            // Re-assigning the same WinitApplicationDelegate refreshes AppKit's cached delegate selector flags.
            id strongDelegate = delegate;
            [app setDelegate:nil];
            [app setDelegate:strongDelegate];
        }
    }
}

void lumora_macos_install_open_handler(LumoraOpenWakeFn wake_fn) {
    @autoreleasepool {
        pthread_mutex_lock(&g_open_lock);
        g_open_wake = wake_fn;
        BOOL install_obs = !g_open_observer_installed;
        g_open_observer_installed = YES;
        pthread_mutex_unlock(&g_open_lock);

        if (install_obs) {
            [[NSNotificationCenter defaultCenter]
                addObserverForName:NSApplicationWillFinishLaunchingNotification
                            object:nil
                             queue:nil
                        usingBlock:^(NSNotification *note) {
                            (void)note;
                            lumora_attach_delegate_open_handlers();
                        }];
        }
        lumora_attach_delegate_open_handlers();
    }
}

char *lumora_macos_take_open_path(void) {
    @autoreleasepool {
        NSString *path = nil;
        pthread_mutex_lock(&g_open_lock);
        if (g_open_paths && g_open_paths.count > 0) {
            path = g_open_paths[0];
            [g_open_paths removeObjectAtIndex:0];
        }
        pthread_mutex_unlock(&g_open_lock);
        if (!path) return NULL;
        const char *utf8 = path.fileSystemRepresentation;
        return utf8 ? strdup(utf8) : NULL;
    }
}

void lumora_macos_free_cstr(char *s) {
    free(s);
}
