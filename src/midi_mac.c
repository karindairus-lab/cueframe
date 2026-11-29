#include <CoreMIDI/CoreMIDI.h>
#include <fcntl.h>
#include <stddef.h>
#include <stdlib.h>
#include <termios.h>
#include <unistd.h>

extern void cueframe_midi_bytes(const unsigned char *bytes, size_t length);
typedef struct { MIDIClientRef client; MIDIPortRef port; } InputPort;

size_t cf_source_count(void) { return MIDIGetNumberOfSources(); }
unsigned int cf_source(size_t i, char *name, size_t length) {
    MIDIEndpointRef source = MIDIGetSource(i);
    CFStringRef value = NULL;
    if (source && MIDIObjectGetStringProperty(source, kMIDIPropertyDisplayName, &value) == noErr && value) {
        CFStringGetCString(value, name, length, kCFStringEncodingUTF8);
        CFRelease(value);
    }
    return source;
}
static void read_packets(const MIDIPacketList *list, void *context, void *connection) {
    (void)context; (void)connection;
    const MIDIPacket *p = &list->packet[0];
    for (UInt32 i = 0; i < list->numPackets; ++i) {
        cueframe_midi_bytes(p->data, p->length);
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
    if (MIDIClientCreate(CFSTR("Cueframe"), NULL, NULL, &p->client) != noErr ||
        MIDIInputPortCreate(p->client, CFSTR("Show input"), read_packets, NULL, &p->port) != noErr ||
        MIDIPortConnectSource(p->port, source, NULL) != noErr) {
        cf_close_input(p);
        return NULL;
    }
    return p;
}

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

void cf_close_serial(int fd) {
    if (fd >= 0) close(fd);
}
