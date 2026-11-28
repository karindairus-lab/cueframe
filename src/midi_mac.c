#include <CoreMIDI/CoreMIDI.h>
#include <stddef.h>
#include <stdlib.h>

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

