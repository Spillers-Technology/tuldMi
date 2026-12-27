#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct VisitStream VisitStream;
typedef struct DualVisitStream DualVisitStream;
typedef struct SpeechModel SpeechModel;
typedef void (*TuldMiClip)(void *, int64_t, int64_t, const uint8_t *, size_t);
typedef void (*TuldMiDualClip)(void *, int64_t, int64_t, const uint8_t *, size_t, const uint8_t *, size_t, const uint8_t *, size_t);
typedef void (*TuldMiBytes)(void *, const uint8_t *, size_t);
typedef void (*TuldMiSamples)(void *, const float *, size_t);

VisitStream *tuldmi_capture_open(const char *vad_path);
void tuldmi_capture_close(VisitStream *capture);
bool tuldmi_capture_push(VisitStream *, const float *, size_t, bool, void *, TuldMiClip);
DualVisitStream *tuldmi_dual_open(const char *vad_path);
void tuldmi_dual_close(DualVisitStream *);
bool tuldmi_dual_push(DualVisitStream *, const float *, const float *, size_t, bool, void *, TuldMiDualClip);
SpeechModel *tuldmi_speech_open(const char *model_path);
void tuldmi_speech_close(SpeechModel *model);
bool tuldmi_speech_transcribe(SpeechModel *, const uint8_t *, size_t, void *, TuldMiBytes);
bool tuldmi_decode(const uint8_t *, size_t, void *, TuldMiSamples);
bool tuldmi_send_visit(const char *, const uint8_t *, size_t, void *, TuldMiBytes);
