#include <AudioToolbox/AudioToolbox.h>
#include <CoreAudio/CoreAudio.h>
#include <CoreAudio/HostTime.h>
#include <math.h>
#include <CoreMIDI/CoreMIDI.h>
#include <IOKit/IOCFPlugIn.h>
#include <IOKit/IOKitLib.h>
#include <IOKit/serial/ioss.h>
#include <IOKit/usb/IOUSBLib.h>
#include <arpa/inet.h>
#include <ctype.h>
#include <errno.h>
#include <fcntl.h>
#include <ifaddrs.h>
#include <net/if.h>
#include <netinet/in.h>
#include <stddef.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <sys/ioctl.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <termios.h>
#include <unistd.h>

extern void lumora_midi_bytes(const unsigned char *bytes, size_t length);
typedef struct { MIDIClientRef client; MIDIPortRef port; } InputPort;
typedef struct { MIDIClientRef client; MIDIPortRef port; MIDIEndpointRef dest; } OutputPort;

/* ---- CoreMIDI Input ---- */

size_t cf_source_count(void) { return MIDIGetNumberOfSources(); }

unsigned int cf_source(size_t i, char *name, size_t length) {
    MIDIEndpointRef source = MIDIGetSource(i);
    if (name && length > 0) name[0] = '\0';
    CFStringRef value = NULL;
    if (source && MIDIObjectGetStringProperty(source, kMIDIPropertyDisplayName, &value) == noErr && value) {
        if (name && length > 0) CFStringGetCString(value, name, (CFIndex)length, kCFStringEncodingUTF8);
        CFRelease(value);
    }
    return source;
}

static void read_packets(const MIDIPacketList *list, void *context, void *connection) {
    (void)context; (void)connection;
    const MIDIPacket *p = &list->packet[0];
    for (UInt32 i = 0; i < list->numPackets; ++i) {
        lumora_midi_bytes(p->data, p->length);
        p = MIDIPacketNext(p);
    }
}

void cf_close_input(InputPort *p) {
    if (!p) return;
    if (p->port) MIDIPortDispose(p->port);
    if (p->client) MIDIClientDispose(p->client);
    free(p);
}

InputPort *cf_open_input(unsigned int source) {
    InputPort *p = calloc(1, sizeof *p);
    if (!p) return NULL;
    if (MIDIClientCreate(CFSTR("Lumora"), NULL, NULL, &p->client) != noErr ||
        MIDIInputPortCreate(p->client, CFSTR("Show input"), read_packets, NULL, &p->port) != noErr ||
        MIDIPortConnectSource(p->port, source, NULL) != noErr) {
        cf_close_input(p);
        return NULL;
    }
    return p;
}

/* ---- CoreMIDI Output ---- */

size_t cf_dest_count(void) { return MIDIGetNumberOfDestinations(); }

unsigned int cf_dest(size_t i, char *name, size_t length) {
    MIDIEndpointRef dest = MIDIGetDestination(i);
    if (name && length > 0) name[0] = '\0';
    CFStringRef value = NULL;
    if (dest && MIDIObjectGetStringProperty(dest, kMIDIPropertyDisplayName, &value) == noErr && value) {
        if (name && length > 0) CFStringGetCString(value, name, (CFIndex)length, kCFStringEncodingUTF8);
        CFRelease(value);
    }
    return dest;
}

void cf_close_output(void *out_port) {
    OutputPort *p = (OutputPort *)out_port;
    if (!p) return;
    if (p->port) MIDIPortDispose(p->port);
    if (p->client) MIDIClientDispose(p->client);
    free(p);
}

void *cf_open_output(unsigned int dest) {
    if (!dest) return NULL;
    OutputPort *p = calloc(1, sizeof *p);
    if (!p) return NULL;
    p->dest = (MIDIEndpointRef)dest;
    if (MIDIClientCreate(CFSTR("Lumora Out"), NULL, NULL, &p->client) != noErr ||
        MIDIOutputPortCreate(p->client, CFSTR("Show output"), &p->port) != noErr) {
        cf_close_output(p);
        return NULL;
    }
    return p;
}

int cf_send_midi(void *out_port, const unsigned char *bytes, size_t len) {
    OutputPort *p = (OutputPort *)out_port;
    if (!p || !p->port || !p->dest || !bytes || len == 0 || len > 256) return -1;
    Byte buffer[320];
    MIDIPacketList *list = (MIDIPacketList *)buffer;
    MIDIPacket *pkt = MIDIPacketListInit(list);
    pkt = MIDIPacketListAdd(list, sizeof(buffer), pkt, 0, (ByteCount)len, bytes);
    if (!pkt) return -1;
    return MIDISend(p->port, p->dest, list) == noErr ? 0 : -1;
}

/* ---- Serial DMX (Enttec Pro 57600 & Open DMX 250000) ---- */

int cf_open_serial(const char *path) {
    if (!path) return -1;
    int fd = open(path, O_RDWR | O_NOCTTY | O_NONBLOCK);
    if (fd < 0) return -1;
    struct termios tty;
    if (tcgetattr(fd, &tty) != 0) {
        close(fd);
        return -1;
    }
    cfmakeraw(&tty);
    cfsetspeed(&tty, B57600);
    tty.c_cflag &= ~(PARENB | CSIZE);
    tty.c_cflag |= (CS8 | CSTOPB | CLOCAL);
    if (tcsetattr(fd, TCSANOW, &tty) != 0) {
        close(fd);
        return -1;
    }
    return fd;
}

int cf_write_serial(int fd, const unsigned char *data, size_t len) {
    if (fd < 0 || !data || len == 0) return -1;
    return (int)write(fd, data, len);
}

int cf_read_serial(int fd, unsigned char *buf, size_t len, int timeout_ms) {
    if (fd < 0 || !buf || len == 0) return -1;
    if (timeout_ms < 0) timeout_ms = 0;
    struct timeval start, now;
    gettimeofday(&start, NULL);
    for (;;) {
        gettimeofday(&now, NULL);
        long elapsed_ms = (now.tv_sec - start.tv_sec) * 1000L + (now.tv_usec - start.tv_usec) / 1000L;
        long rem_ms = (long)timeout_ms - elapsed_ms;
        if (rem_ms < 0) rem_ms = 0;
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET(fd, &rfds);
        struct timeval tv;
        tv.tv_sec = rem_ms / 1000;
        tv.tv_usec = (int)((rem_ms % 1000) * 1000);
        int sel = select(fd + 1, &rfds, NULL, NULL, &tv);
        if (sel < 0) {
            if (errno == EINTR) continue;
            return -1;
        }
        if (sel == 0) return 0;
        ssize_t n = read(fd, buf, len);
        if (n > 0) return (int)n;
        if (n == 0) return 0;
        if (errno == EAGAIN || errno == EWOULDBLOCK || errno == EINTR) {
            if (rem_ms == 0) return 0;
            continue;
        }
        return -1;
    }
}

void cf_flush_serial_in(int fd) {
    if (fd >= 0) tcflush(fd, TCIFLUSH);
}

int cf_bind_udp_reuse(uint16_t port) {
    int fd = socket(AF_INET, SOCK_DGRAM, 0);
    if (fd < 0) return -1;
    int one = 1;
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEADDR, &one, sizeof(one));
#ifdef SO_REUSEPORT
    (void)setsockopt(fd, SOL_SOCKET, SO_REUSEPORT, &one, sizeof(one));
#endif
    (void)setsockopt(fd, SOL_SOCKET, SO_BROADCAST, &one, sizeof(one));
    struct sockaddr_in addr;
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_ANY);
    addr.sin_port = htons(port);
    if (bind(fd, (struct sockaddr *)&addr, sizeof(addr)) != 0) {
        close(fd);
        return -1;
    }
    return fd;
}

void cf_close_serial(int fd) {
    if (fd >= 0) close(fd);
}

int cf_open_serial_250k(const char *path) {
    if (!path) return -1;
    int fd = open(path, O_RDWR | O_NOCTTY | O_NONBLOCK);
    if (fd < 0) return -1;
    struct termios tty;
    if (tcgetattr(fd, &tty) != 0) {
        close(fd);
        return -1;
    }
    cfmakeraw(&tty);
    tty.c_cflag &= ~(PARENB | CSIZE);
    tty.c_cflag |= (CS8 | CSTOPB | CLOCAL);
    if (tcsetattr(fd, TCSANOW, &tty) != 0) {
        close(fd);
        return -1;
    }
    speed_t speed = 250000;
    if (ioctl(fd, IOSSIOSPEED, &speed) == -1) {
        close(fd);
        return -1;
    }
    return fd;
}

int cf_write_opendmx_frame(int fd, const unsigned char *dmx512) {
    if (fd < 0 || !dmx512) return -1;
    if (ioctl(fd, TIOCSBRK, 0) == -1) return -1;
    usleep(110);
    if (ioctl(fd, TIOCCBRK, 0) == -1) return -1;
    usleep(16);

    unsigned char frame[513];
    frame[0] = 0x00;
    memcpy(frame + 1, dmx512, 512);

    size_t total = 0;
    int retries = 0;
    while (total < sizeof(frame)) {
        ssize_t n = write(fd, frame + total, sizeof(frame) - total);
        if (n > 0) {
            total += (size_t)n;
        } else if (n < 0 && (errno == EAGAIN || errno == EWOULDBLOCK) && retries < 20) {
            retries++;
            usleep(500);
        } else {
            return total > 0 ? (int)total : -1;
        }
    }
    return (int)total;
}

/* Returns 1 for Enttec Pro / DMXKing, 0 for Open DMX / FTDI, -1 on open error. */
int cf_probe_usb_dmx(const char *path) {
    int fd = cf_open_serial(path);
    if (fd < 0) return -1;
    tcflush(fd, TCIOFLUSH);

    static const unsigned char req[5] = { 0x7E, 3, 0, 0, 0xE7 };
    if (write(fd, req, sizeof(req)) != (ssize_t)sizeof(req)) {
        close(fd);
        return 0;
    }

    struct timeval start, now;
    gettimeofday(&start, NULL);
    unsigned char buf[128];
    size_t filled = 0;
    int found_pro = 0;

    while (!found_pro) {
        gettimeofday(&now, NULL);
        long elapsed_ms = (now.tv_sec - start.tv_sec) * 1000L + (now.tv_usec - start.tv_usec) / 1000L;
        if (elapsed_ms >= 120) break;

        long rem_ms = 120 - elapsed_ms;
        fd_set rfds;
        FD_ZERO(&rfds);
        FD_SET(fd, &rfds);
        struct timeval tv;
        tv.tv_sec = rem_ms / 1000;
        tv.tv_usec = (int)((rem_ms % 1000) * 1000);

        int sel = select(fd + 1, &rfds, NULL, NULL, &tv);
        if (sel <= 0) {
            if (sel < 0 && errno == EINTR) continue;
            break;
        }
        if (filled < sizeof(buf)) {
            ssize_t n = read(fd, buf + filled, sizeof(buf) - filled);
            if (n > 0) {
                filled += (size_t)n;
                for (size_t i = 0; i + 1 < filled; ++i) {
                    if (buf[i] == 0x7E && buf[i + 1] == 3) {
                        found_pro = 1;
                        break;
                    }
                }
            }
        } else {
            break;
        }
    }

    close(fd);
    return found_pro ? 1 : 0;
}

/* ---- uDMX (VID 0x16C0 / PID 0x05DC) via IOKit USB ---- */

static io_service_t find_udmx_service(void) {
    const char *classes[2] = { "IOUSBHostDevice", kIOUSBDeviceClassName };
    SInt32 vid = 0x16C0;
    SInt32 pid = 0x05DC;
    for (int i = 0; i < 2; ++i) {
        CFMutableDictionaryRef dict = IOServiceMatching(classes[i]);
        if (!dict) continue;
        CFNumberRef vnum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &vid);
        CFNumberRef pnum = CFNumberCreate(kCFAllocatorDefault, kCFNumberSInt32Type, &pid);
        if (vnum && pnum) {
            CFDictionarySetValue(dict, CFSTR(kUSBVendorID), vnum);
            CFDictionarySetValue(dict, CFSTR(kUSBProductID), pnum);
        }
        if (vnum) CFRelease(vnum);
        if (pnum) CFRelease(pnum);
        io_service_t svc = IOServiceGetMatchingService(kIOMasterPortDefault, dict);
        if (svc) return svc;
    }
    return 0;
}

int cf_udmx_present(void) {
    io_service_t svc = find_udmx_service();
    if (!svc) return 0;
    IOObjectRelease(svc);
    return 1;
}

int cf_udmx_send(const unsigned char *dmx512) {
    if (!dmx512) return -1;
    io_service_t svc = find_udmx_service();
    if (!svc) return -1;

    IOCFPlugInInterface **plug = NULL;
    SInt32 score = 0;
    kern_return_t kr = IOCreatePlugInInterfaceForService(
        svc, kIOUSBDeviceUserClientTypeID, kIOCFPlugInInterfaceID, &plug, &score);
    IOObjectRelease(svc);
    if (kr != KERN_SUCCESS || !plug) return -1;

    IOUSBDeviceInterface **dev = NULL;
    HRESULT hr = (*plug)->QueryInterface(plug, CFUUIDGetUUIDBytes(kIOUSBDeviceInterfaceID), (LPVOID *)&dev);
    (*plug)->Release(plug);
    if (hr != S_OK || !dev) return -1;

    int rc = -1;
    if ((*dev)->USBDeviceOpen(dev) == kIOReturnSuccess) {
        IOUSBDevRequest req;
        memset(&req, 0, sizeof(req));
        req.bmRequestType = USBmakebmRequestType(kUSBOut, kUSBVendor, kUSBDevice);
        req.bRequest = 2; /* cmd_SetChannelRange */
        req.wValue = 512;
        req.wIndex = 0;
        req.wLength = 512;
        req.pData = (void *)dmx512;
        if ((*dev)->DeviceRequest(dev, &req) == kIOReturnSuccess) {
            rc = 0;
        }
        (*dev)->USBDeviceClose(dev);
    }
    (*dev)->Release(dev);
    return rc;
}

/* ---- Active IPv4 Broadcast Addresses (Host Byte Order) ----
 * Each entry written to out_ips is an IPv4 address in host byte order
 * (e.g. 0xC0A801FF for 192.168.1.255), matching Rust's Ipv4Addr::from(u32).
 */
size_t cf_ipv4_broadcasts(unsigned int *out_ips, size_t max_count) {
    if (!out_ips || max_count == 0) return 0;
    struct ifaddrs *ifap = NULL;
    if (getifaddrs(&ifap) != 0 || !ifap) return 0;

    size_t count = 0;
    for (struct ifaddrs *ifa = ifap; ifa != NULL && count < max_count; ifa = ifa->ifa_next) {
        if (!ifa->ifa_addr || ifa->ifa_addr->sa_family != AF_INET) continue;
        if (!(ifa->ifa_flags & IFF_UP) || !(ifa->ifa_flags & IFF_BROADCAST)) continue;
        if (ifa->ifa_flags & IFF_LOOPBACK) continue;
        if (!ifa->ifa_broadaddr || ifa->ifa_broadaddr->sa_family != AF_INET) continue;

        uint32_t ip = ntohl(((struct sockaddr_in *)ifa->ifa_broadaddr)->sin_addr.s_addr);
        if (ip == 0) continue;

        int dup = 0;
        for (size_t j = 0; j < count; ++j) {
            if (out_ips[j] == ip) { dup = 1; break; }
        }
        if (!dup) {
            out_ips[count++] = (unsigned int)ip;
        }
    }

    freeifaddrs(ifap);
    return count;
}

/* CoreAudio capture. A dedicated LTC stream preserves every input channel. */
unsigned int cf_input_channels(AudioDeviceID dev) {
    AudioObjectPropertyAddress addr = {
        kAudioDevicePropertyStreamConfiguration,
        kAudioDevicePropertyScopeInput,
        0
    };
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(dev, &addr, 0, NULL, &size) != noErr || size == 0) {
        return 0;
    }
    AudioBufferList *list = (AudioBufferList *)malloc(size);
    if (!list) return 0;
    int has_input = 0;
    if (AudioObjectGetPropertyData(dev, &addr, 0, NULL, &size, list) == noErr) {
        UInt32 channels = 0;
        for (UInt32 i = 0; i < list->mNumberBuffers; ++i) {
            channels += list->mBuffers[i].mNumberChannels;
        }
        if (channels > 0 && channels <= 256) has_input = (int)channels;
    }
    free(list);
    return has_input;
}

static size_t collect_audio_input_devices(AudioDeviceID *out_ids, size_t max_ids) {
    AudioObjectPropertyAddress addr = {
        kAudioHardwarePropertyDevices,
        kAudioObjectPropertyScopeGlobal,
        0
    };
    UInt32 size = 0;
    if (AudioObjectGetPropertyDataSize(kAudioObjectSystemObject, &addr, 0, NULL, &size) != noErr || size == 0) {
        return 0;
    }
    size_t total = (size_t)(size / sizeof(AudioDeviceID));
    if (total == 0) return 0;
    AudioDeviceID *all = (AudioDeviceID *)malloc(size);
    if (!all) return 0;
    size_t found = 0;
    if (AudioObjectGetPropertyData(kAudioObjectSystemObject, &addr, 0, NULL, &size, all) == noErr) {
        for (size_t i = 0; i < total; ++i) {
            if (cf_input_channels(all[i])) {
                if (out_ids && found < max_ids) {
                    out_ids[found] = all[i];
                }
                found++;
            }
        }
    }
    free(all);
    return found;
}

static int str_contains_ci(const char *haystack, const char *needle) {
    if (!haystack || !needle || !needle[0]) return 0;
    size_t nlen = strlen(needle);
    for (const char *p = haystack; *p; ++p) {
        size_t j = 0;
        while (j < nlen && p[j] && tolower((unsigned char)p[j]) == tolower((unsigned char)needle[j])) {
            j++;
        }
        if (j == nlen) return 1;
    }
    return 0;
}

static int is_loopback_name(const char *name) {
    static const char *const kKeywords[] = {
        "BlackHole",
        "Loopback",
        "Soundflower",
        "Aggregate",
        "Virtual",
        "Stereo Mix",
        "What U Hear"
    };
    if (!name || !name[0]) return 0;
    for (size_t i = 0; i < sizeof(kKeywords) / sizeof(kKeywords[0]); ++i) {
        if (str_contains_ci(name, kKeywords[i])) return 1;
    }
    return 0;
}

size_t cf_audio_input_count(void) {
    return collect_audio_input_devices(NULL, 0);
}

unsigned int cf_audio_input_info(size_t i, char *name, size_t len, int *is_loopback) {
    if (name && len > 0) name[0] = '\0';
    if (is_loopback) *is_loopback = 0;

    size_t count = collect_audio_input_devices(NULL, 0);
    if (i >= count) return 0;

    AudioDeviceID *ids = (AudioDeviceID *)malloc(count * sizeof(AudioDeviceID));
    if (!ids) return 0;
    size_t got = collect_audio_input_devices(ids, count);
    AudioDeviceID dev = (i < got) ? ids[i] : 0;
    free(ids);
    if (dev == 0) return 0;

    char local_name[256];
    local_name[0] = '\0';
    AudioObjectPropertyAddress addr = {
        kAudioObjectPropertyName,
        kAudioObjectPropertyScopeGlobal,
        0
    };
    CFStringRef cf_name = NULL;
    UInt32 prop_size = sizeof(cf_name);
    if (AudioObjectGetPropertyData(dev, &addr, 0, NULL, &prop_size, &cf_name) == noErr && cf_name) {
        CFStringGetCString(cf_name, local_name, (CFIndex)sizeof(local_name), kCFStringEncodingUTF8);
        if (name && len > 0) {
            CFStringGetCString(cf_name, name, (CFIndex)len, kCFStringEncodingUTF8);
        }
        CFRelease(cf_name);
    }
    if (is_loopback) {
        *is_loopback = is_loopback_name(local_name);
    }
    return (unsigned int)dev;
}

typedef void (*AudioSink)(void *,const float *,size_t,int64_t,uint64_t);

typedef struct {
    AudioQueueRef queue;
    AudioQueueBufferRef buffers[3];
    void *context;
    AudioSink sink;
    uint32_t channels;
    uint32_t rate;
    int64_t next;
} AudioInputHandle;

static void audio_input_callback(
    void *inUserData,
    AudioQueueRef inAQ,
    AudioQueueBufferRef inBuffer,
    const AudioTimeStamp *inStartTime,
    UInt32 inNumberPacketDescriptions,
    const AudioStreamPacketDescription *inPacketDescs
) {
    (void)inNumberPacketDescriptions;
    (void)inPacketDescs;
    if (!inBuffer) return;
    AudioInputHandle *h = (AudioInputHandle *)inUserData;
    size_t count = (size_t)(inBuffer->mAudioDataByteSize / sizeof(float));
    if (count > 0 && inBuffer->mAudioData && count % h->channels == 0) {
        int64_t first = h->next;
        if (inStartTime && (inStartTime->mFlags & kAudioTimeStampSampleTimeValid)
                && isfinite(inStartTime->mSampleTime)) {
            first = (int64_t)llround(inStartTime->mSampleTime);
        }
        h->next = first + (int64_t)(count / h->channels);
        uint64_t age = (uint64_t)(count / h->channels) * 1000000000ULL / h->rate;
        if (inStartTime && (inStartTime->mFlags & kAudioTimeStampHostTimeValid)) {
            const uint64_t now = AudioGetCurrentHostTime();
            if (now >= inStartTime->mHostTime) {
                age = AudioConvertHostTimeToNanos(now - inStartTime->mHostTime);
            }
        }
        h->sink(h->context, (const float *)inBuffer->mAudioData, count, first, age);
    }
    AudioQueueEnqueueBuffer(inAQ, inBuffer, 0, NULL);
}

void cf_close_audio_input(void *handle) {
    AudioInputHandle *h = (AudioInputHandle *)handle;
    if (!h) return;
    if (h->queue) {
        AudioQueueStop(h->queue, true);
        AudioQueueDispose(h->queue, true);
        h->queue = NULL;
    }
    free(h);
}

unsigned int cf_input_rate(AudioDeviceID device_id) {
    AudioObjectPropertyAddress address = {kAudioDevicePropertyNominalSampleRate,kAudioObjectPropertyScopeGlobal,0};
    Float64 rate = 0;
    UInt32 size = sizeof(rate);
    if (AudioObjectGetPropertyData(device_id,&address,0,NULL,&size,&rate) != noErr ||
            !isfinite(rate) || rate < 32000 || rate > 192000) return 0;
    return (unsigned int)llround(rate);
}

void *cf_open_audio_input(unsigned int device_id, unsigned int channels, unsigned int rate, void *context, AudioSink sink) {
    if (!context || !sink || channels == 0 || channels > 256 || !rate) return NULL;
    AudioInputHandle *h = (AudioInputHandle *)calloc(1, sizeof(*h));
    if (!h) return NULL;

    AudioStreamBasicDescription fmt;
    memset(&fmt, 0, sizeof(fmt));
    h->context = context;
    h->sink = sink;
    h->channels = channels;
    h->rate = rate;
    fmt.mSampleRate = (Float64)rate;
    fmt.mFormatID = kAudioFormatLinearPCM;
    fmt.mFormatFlags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsPacked;
    fmt.mFramesPerPacket = 1;
    fmt.mChannelsPerFrame = channels;
    fmt.mBitsPerChannel = 32;
    fmt.mBytesPerFrame = channels * (UInt32)sizeof(float);
    fmt.mBytesPerPacket = fmt.mBytesPerFrame;

    if (AudioQueueNewInput(&fmt, audio_input_callback, h, NULL, NULL, 0, &h->queue) != noErr || !h->queue) {
        free(h);
        return NULL;
    }

    if (device_id != 0) {
        AudioObjectPropertyAddress addr = {
            kAudioDevicePropertyDeviceUID,
            kAudioObjectPropertyScopeGlobal,
            0
        };
        CFStringRef uid = NULL;
        UInt32 prop_size = sizeof(uid);
        if (AudioObjectGetPropertyData((AudioDeviceID)device_id, &addr, 0, NULL, &prop_size, &uid) == noErr && uid) {
            OSStatus st = AudioQueueSetProperty(h->queue, kAudioQueueProperty_CurrentDevice, &uid, sizeof(uid));
            CFRelease(uid);
            if (st != noErr) {
                cf_close_audio_input(h);
                return NULL;
            }
        } else {
            // The selected device disappeared. Do not open the system microphone instead.
            cf_close_audio_input(h);
            return NULL;
        }
    }

    const UInt32 buf_bytes = 512U * fmt.mBytesPerFrame;
    for (int i = 0; i < 3; ++i) {
        if (AudioQueueAllocateBuffer(h->queue, buf_bytes, &h->buffers[i]) != noErr ||
            AudioQueueEnqueueBuffer(h->queue, h->buffers[i], 0, NULL) != noErr) {
            cf_close_audio_input(h);
            return NULL;
        }
    }

    if (AudioQueueStart(h->queue, NULL) != noErr) {
        cf_close_audio_input(h);
        return NULL;
    }

    return h;
}
