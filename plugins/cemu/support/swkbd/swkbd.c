#include <wut.h>
#include <coreinit/dynload.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <coreinit/internal.h>
#include <coreinit/filesystem.h>
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

#define FORM_LENGTH 512
#define LEARN_DIC_SIZE 0xA460
#define LEARN_DIC_MAGIC 0x4E4A4443
#define LEARN_DIC_ENTRIES 1000

typedef struct Receiver Receiver;

typedef struct
{
   uint32_t from;
   uint32_t to;
} DirtyInfo;

typedef void (*DirtyString)(Receiver *receiver, const DirtyInfo *info);

struct Receiver
{
   void **vtable;
};

typedef struct
{
   Receiver *receiver;
   uint16_t *buffer;
   int32_t size;
   int32_t fixedLimit;
   int32_t cursor;
   int32_t selectFrom;
} ReceiverArg;
WUT_CHECK_SIZE(ReceiverArg, 0x18);

typedef struct
{
   uint8_t config[0xA8];
   ReceiverArg receiver;
} KeyboardArg;
WUT_CHECK_SIZE(KeyboardArg, 0xC0);

typedef struct
{
   KeyboardArg keyboard;
   uint32_t type;
   int32_t unknown;
   const uint16_t *initialText;
   const uint16_t *hintText;
   int32_t maxLength;
} AppearArg;
WUT_CHECK_OFFSET(AppearArg, 0xC8, initialText);
WUT_CHECK_OFFSET(AppearArg, 0xD0, maxLength);

typedef struct
{
   uint32_t maxLength;
   uint32_t initialLength;
   uint32_t hintLength;
} RequestHeader;

typedef struct
{
   uint32_t cancelled;
   uint32_t length;
} ReplyHeader;

static struct
{
   bool active;
   bool decided;
   bool cancelled;
   int32_t countdown;
   int32_t maxLength;
   int32_t length;
   ReceiverArg receiver;
   uint16_t form[FORM_LENGTH];
   int32_t needFont;
   int32_t needPredict;
} state;

static DirtyInfo dirty;
static uint32_t requests;
static bool connected;
static FSClient client;
static FSCmdBlock block;
static uint8_t io[0x1000] __attribute__((aligned(0x40)));

static const char CHANNEL[] = "/vol/storage_mlc01/sys/title/0005001b/1004f000/content/00/swkbd/polymer";

static void SetForm(const uint16_t *text);

static uint32_t
Length(const uint16_t *text)
{
   uint32_t length = 0;
   while (text && text[length] && length < FORM_LENGTH - 1) {
      length++;
   }
   return length;
}

static void
Path(char *path, const char *kind)
{
   __os_snprintf(path, 128, "%s/%s-%u", CHANNEL, kind, requests);
}

static void
Request(const uint16_t *hint)
{
   if (!connected) {
      FSInit();
      connected = FSAddClient(&client, FS_ERROR_FLAG_ALL) == FS_STATUS_OK;
      FSInitCmdBlock(&block);
   }
   requests++;
   RequestHeader *header = (RequestHeader *)io;
   header->maxLength = state.maxLength;
   header->initialLength = state.length;
   header->hintLength = Length(hint);
   uint16_t *units = (uint16_t *)(header + 1);
   memcpy(units, state.form, state.length * sizeof(uint16_t));
   memcpy(units + state.length, hint, header->hintLength * sizeof(uint16_t));
   uint32_t size = sizeof(RequestHeader) + (header->initialLength + header->hintLength) * sizeof(uint16_t);
   char path[128];
   Path(path, "request");
   FSFileHandle handle;
   if (FSOpenFile(&client, &block, path, "w", &handle, FS_ERROR_FLAG_ALL) == FS_STATUS_OK) {
      FSWriteFile(&client, &block, io, 1, size, handle, 0, FS_ERROR_FLAG_ALL);
      FSCloseFile(&client, &block, handle, FS_ERROR_FLAG_ALL);
   }
}

static bool
Receive(void)
{
   char path[128];
   Path(path, "reply");
   FSFileHandle handle;
   if (FSOpenFile(&client, &block, path, "r", &handle, FS_ERROR_FLAG_ALL) != FS_STATUS_OK) {
      return false;
   }
   int32_t read = FSReadFile(&client, &block, io, 1, sizeof(io) - 2, handle, 0, FS_ERROR_FLAG_ALL);
   FSCloseFile(&client, &block, handle, FS_ERROR_FLAG_ALL);
   FSRemove(&client, &block, path, FS_ERROR_FLAG_ALL);
   Path(path, "request");
   FSRemove(&client, &block, path, FS_ERROR_FLAG_ALL);
   ReplyHeader *header = (ReplyHeader *)io;
   uint16_t *units = (uint16_t *)(header + 1);
   uint32_t length = read < (int32_t)sizeof(ReplyHeader) ? 0 : header->length;
   units[length < (sizeof(io) - sizeof(ReplyHeader)) / 2 ? length : 0] = 0;
   state.cancelled = read < (int32_t)sizeof(ReplyHeader) || header->cancelled;
   SetForm(units);
   return true;
}

static void
SetForm(const uint16_t *text)
{
   state.length = 0;
   while (text && text[state.length] && state.length < state.maxLength) {
      state.form[state.length] = text[state.length];
      state.length++;
   }
   state.form[state.length] = 0;
}

static void
Appear(int32_t maxLength)
{
   state.active = true;
   state.decided = false;
   state.cancelled = false;
   state.countdown = 0;
   state.maxLength = (maxLength <= 0 || maxLength >= FORM_LENGTH) ? FORM_LENGTH - 1 : maxLength;
   state.length = 0;
   state.form[0] = 0;
}

static void
Deliver(void)
{
   state.decided = true;
   if (state.cancelled) {
      return;
   }
   ReceiverArg *receiver = &state.receiver;
   if (receiver->buffer && receiver->size > 1) {
      int32_t count = state.length < receiver->size - 1 ? state.length : receiver->size - 1;
      memcpy(receiver->buffer, state.form, count * sizeof(uint16_t));
      receiver->buffer[count] = 0;
   }
   if (receiver->receiver && receiver->receiver->vtable && receiver->receiver->vtable[3]) {
      dirty.from = 0;
      dirty.to = 0;
      ((DirtyString)receiver->receiver->vtable[3])(receiver->receiver, &dirty);
   }
}

bool
SwkbdCreate__3RplFPUcQ3_2nn5swkbd10RegionTypeUiP8FSClient(void *work, uint32_t region, uint32_t unknown, void *client)
{
   memset(&state, 0, sizeof(state));
   OSSleepTicks(OSSecondsToTicks(1));
   state.needFont = 3;
   state.needPredict = 3;
   return true;
}

void
SwkbdDestroy__3RplFv(void)
{
   memset(&state, 0, sizeof(state));
}

void
SwkbdCalc__3RplFRCQ3_2nn5swkbd14ControllerInfo(const void *info)
{
   if (!state.active || state.decided || ++state.countdown % 10 != 0) {
      return;
   }
   if (Receive()) {
      Deliver();
   }
}

uint32_t
SwkbdGetStateKeyboard__3RplFv(void)
{
   return state.active ? 2 : 0;
}

uint32_t
SwkbdGetStateInputForm__3RplFv(void)
{
   return state.active ? 2 : 0;
}

void
SwkbdSetReceiver__3RplFRCQ3_2nn5swkbd11ReceiverArg(const ReceiverArg *arg)
{
   state.receiver = *arg;
}

bool
SwkbdAppearInputForm__3RplFRCQ3_2nn5swkbd9AppearArg(const AppearArg *arg)
{
   Appear(arg->maxLength);
   SetForm(arg->initialText);
   Request(arg->hintText);
   return true;
}

bool
SwkbdAppearKeyboard__3RplFRCQ3_2nn5swkbd11KeyboardArg(const KeyboardArg *arg)
{
   Appear(arg->receiver.size - 1);
   state.receiver = arg->receiver;
   SetForm(arg->receiver.buffer);
   Request(NULL);
   return true;
}

bool
SwkbdDisappearInputForm__3RplFv(void)
{
   state.active = false;
   return true;
}

bool
SwkbdDisappearKeyboard__3RplFv(void)
{
   state.active = false;
   return true;
}

const uint16_t *
SwkbdGetInputFormString__3RplFv(void)
{
   return state.form;
}

void
SwkbdSetInputFormString__3RplFPCw(const uint16_t *text)
{
   SetForm(text);
}

bool
SwkbdIsDecideOkButton__3RplFPb(bool *unused)
{
   return state.decided && !state.cancelled;
}

bool
SwkbdIsDecideCancelButton__3RplFPb(bool *unused)
{
   return state.decided && state.cancelled;
}

bool
SwkbdInitLearnDic__3RplFPv(void *dictionary)
{
   if (!dictionary) {
      return false;
   }
   uint32_t *words = dictionary;
   uint32_t first = 0x48;
   uint32_t second = first + (LEARN_DIC_ENTRIES + 1) * 2;
   uint32_t end = second + (LEARN_DIC_ENTRIES + 1) * 2;
   memset(dictionary, 0, LEARN_DIC_SIZE);
   words[0] = LEARN_DIC_MAGIC;
   words[1] = 0x30000;
   words[2] = 0x80020000;
   words[3] = LEARN_DIC_SIZE - 0x48;
   words[4] = 0x2C;
   words[5] = 0x6E;
   words[6] = 0x6E;
   words[7] = end;
   words[10] = LEARN_DIC_ENTRIES;
   words[11] = 0x20;
   words[15] = first;
   words[16] = second;
   words[17] = end + LEARN_DIC_ENTRIES * 0x20;
   words[LEARN_DIC_SIZE / 4 - 1] = LEARN_DIC_MAGIC;
   return true;
}

bool
SwkbdGetDrawStringInfo__3RplFPQ3_2nn5swkbd14DrawStringInfo(uint32_t *info)
{
   memset(info, 0xFF, 6 * sizeof(uint32_t));
   info[6] = 0;
   return true;
}

bool
SwkbdGetKeyboardCondition__3RplFPQ3_2nn5swkbd17KeyboardCondition(uint32_t *condition)
{
   condition[0] = 0;
   condition[1] = 0;
   return true;
}

bool
SwkbdIsNeedCalcSubThreadFont__3RplFv(void)
{
   return state.needFont > 0;
}

bool
SwkbdIsNeedCalcSubThreadPredict__3RplFv(void)
{
   return state.needPredict > 0;
}

void
SwkbdCalcSubThreadFont__3RplFv(void)
{
   if (state.needFont > 0) {
      state.needFont--;
      OSSleepTicks(OSMillisecondsToTicks(5));
   }
}

void
SwkbdCalcSubThreadPredict__3RplFv(void)
{
   if (state.needPredict > 0) {
      state.needPredict--;
      OSSleepTicks(OSMillisecondsToTicks(5));
   }
}

bool
SwkbdIsCoveredWithSubWindow__3RplFv(void)
{
   return false;
}

bool
SwkbdIsKeyboardTarget__3RplFPQ3_2nn5swkbd14IEventReceiver(const Receiver *receiver)
{
   return state.active && receiver == state.receiver.receiver;
}

bool
SwkbdIsSelectCursorActive__3RplFv(void)
{
   return false;
}

void SwkbdConfirmUnfixAll__3RplFv(void) {}
void SwkbdDrawDRC__3RplFv(void) {}
void SwkbdDrawTV__3RplFv(void) {}
void SwkbdInactivateSelectCursor__3RplFv(void) {}
void SwkbdMuteAllSound__3RplFb(bool mute) {}
void SwkbdSetControllerRemo__3RplFQ3_2nn5swkbd14ControllerType(uint32_t type) {}
void SwkbdSetCursorPos__3RplFi(int32_t position) {}
void SwkbdSetEnableOkButton__3RplFb(bool enable) {}
void SwkbdSetSelectFrom__3RplFi(int32_t position) {}
void SwkbdSetUserControllerEventObj__3RplFPQ3_2nn5swkbd19IControllerEventObj(void *object) {}
void SwkbdSetUserSoundObj__3RplFPQ3_2nn5swkbd9ISoundObj(void *object) {}

int
__rpl_start(OSDynLoad_EntryReason reason, OSDynLoad_Module module)
{
   return 0;
}
