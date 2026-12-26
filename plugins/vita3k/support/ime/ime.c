#include <psp2/ime_dialog.h>
#include <psp2/io/fcntl.h>
#include <psp2/io/stat.h>
#include <psp2/kernel/clib.h>
#include <psp2/kernel/modulemgr.h>
#include <psp2/kernel/processmgr.h>
#include <psp2/libime.h>
#include <stdbool.h>

#define MAX_TEXT SCE_IME_DIALOG_MAX_TEXT_LENGTH
#define MAX_TITLE SCE_IME_DIALOG_MAX_TITLE_LENGTH
#define MAX_MODULES 128
#define POLL_INTERVAL 100000

typedef struct {
   uint32_t size;
   const char *module;
   uint32_t library;
   uint32_t function;
   const void *hook;
} HookArgs;

typedef struct {
   uint32_t maxLength;
   uint32_t initialLength;
   uint32_t titleLength;
   uint32_t cancelable;
} RequestHeader;

typedef struct {
   uint32_t cancelled;
   uint32_t length;
} ReplyHeader;

typedef struct {
   uint32_t nid;
   const void *hook;
} Replacement;

int taiHookFunctionImportForUser(uint32_t *hook, const HookArgs *args);

static const char CHANNEL[] = "host0:polymer";
static const SceImeRect KEYBOARD = { 0, 237, 960, 307 };

static union {
   RequestHeader request;
   ReplyHeader reply;
   uint8_t bytes[sizeof(RequestHeader) + (MAX_TEXT + MAX_TITLE + 1) * sizeof(SceWChar16)];
} io;
static uint32_t requests;
static SceUInt64 polled;

static struct {
   SceCommonDialogStatus status;
   SceImeDialogResult result;
   SceWChar16 *buffer;
   uint32_t maxLength;
   uint32_t request;
} dialog;

static struct {
   bool open;
   bool announced;
   SceImeParam param;
   SceWChar16 text[MAX_TEXT + 1];
   uint32_t request;
} ime;

static uint32_t
Length(const SceWChar16 *text, uint32_t limit)
{
   uint32_t length = 0;
   while (text && length < limit && text[length]) {
      length++;
   }
   return length;
}

static uint32_t
Limit(uint32_t maxLength)
{
   return maxLength < MAX_TEXT ? maxLength : MAX_TEXT;
}

static void
Path(char path[64], const char *kind, uint32_t request)
{
   sceClibSnprintf(path, 64, "%s/%s-%u", CHANNEL, kind, request);
}

static uint32_t
Request(const SceWChar16 *title, const SceWChar16 *initial, uint32_t maxLength, bool cancelable)
{
   io.request.maxLength = maxLength;
   io.request.initialLength = Length(initial, maxLength);
   io.request.titleLength = Length(title, MAX_TITLE);
   io.request.cancelable = cancelable;
   SceWChar16 *units = (SceWChar16 *)(&io.request + 1);
   sceClibMemcpy(units, initial, io.request.initialLength * sizeof(SceWChar16));
   sceClibMemcpy(units + io.request.initialLength, title, io.request.titleLength * sizeof(SceWChar16));
   uint32_t size = sizeof(RequestHeader) + (io.request.initialLength + io.request.titleLength) * sizeof(SceWChar16);
   char path[64];
   Path(path, "request", ++requests);
   SceUID file = sceIoOpen(path, SCE_O_WRONLY | SCE_O_CREAT | SCE_O_TRUNC, 0666);
   if (file < 0) {
      return 0;
   }
   sceIoWrite(file, io.bytes, size);
   sceIoClose(file);
   return requests;
}

static bool
Receive(uint32_t request, SceWChar16 *text, uint32_t maxLength, bool *cancelled)
{
   SceUInt64 now = sceKernelGetProcessTimeWide();
   if (now - polled < POLL_INTERVAL) {
      return false;
   }
   polled = now;
   char path[64];
   SceIoStat stat;
   Path(path, "reply", request);
   if (sceIoGetstat(path, &stat) < 0) {
      return false;
   }
   SceUID file = sceIoOpen(path, SCE_O_RDONLY, 0);
   if (file < 0) {
      return false;
   }
   int read = sceIoRead(file, io.bytes, sizeof(io));
   sceIoClose(file);
   sceIoRemove(path);
   Path(path, "request", request);
   sceIoRemove(path);
   *cancelled = read < (int)sizeof(ReplyHeader) || io.reply.cancelled;
   if (!*cancelled && text) {
      uint32_t length = io.reply.length < maxLength ? io.reply.length : maxLength;
      sceClibMemcpy(text, &io.reply + 1, length * sizeof(SceWChar16));
      text[length] = 0;
   }
   return true;
}

static void
Finish(SceInt32 result, SceInt32 button)
{
   dialog.status = SCE_COMMON_DIALOG_STATUS_FINISHED;
   dialog.result.result = result;
   dialog.result.button = button;
}

static SceCommonDialogStatus
DialogGetStatus(void)
{
   bool cancelled;
   if (dialog.status == SCE_COMMON_DIALOG_STATUS_RUNNING &&
       Receive(dialog.request, dialog.buffer, dialog.maxLength, &cancelled)) {
      Finish(cancelled ? SCE_COMMON_DIALOG_RESULT_USER_CANCELED : SCE_COMMON_DIALOG_RESULT_OK,
             cancelled ? SCE_IME_DIALOG_BUTTON_CLOSE : SCE_IME_DIALOG_BUTTON_ENTER);
   }
   return dialog.status;
}

static SceInt32
DialogInit(const SceImeDialogParam *param)
{
   if (!param) {
      return SCE_COMMON_DIALOG_ERROR_NULL;
   }
   if (dialog.status != SCE_COMMON_DIALOG_STATUS_NONE) {
      return SCE_COMMON_DIALOG_ERROR_BUSY;
   }
   sceClibMemset(&dialog, 0, sizeof(dialog));
   dialog.buffer = param->inputTextBuffer;
   dialog.maxLength = Limit(param->maxTextLength);
   dialog.request = Request(param->title, param->initialText, dialog.maxLength,
                            param->dialogMode == SCE_IME_DIALOG_DIALOG_MODE_WITH_CANCEL);
   if (!dialog.request) {
      return SCE_IME_DIALOG_ERROR_INTERNAL;
   }
   dialog.status = SCE_COMMON_DIALOG_STATUS_RUNNING;
   return 0;
}

static SceInt32
DialogAbort(void)
{
   if (dialog.status == SCE_COMMON_DIALOG_STATUS_NONE) {
      return SCE_COMMON_DIALOG_ERROR_NOT_IN_USE;
   }
   if (dialog.status == SCE_COMMON_DIALOG_STATUS_RUNNING) {
      Finish(SCE_COMMON_DIALOG_RESULT_ABORTED, SCE_IME_DIALOG_BUTTON_NONE);
   }
   return 0;
}

static SceInt32
DialogGetResult(SceImeDialogResult *result)
{
   if (!result) {
      return SCE_COMMON_DIALOG_ERROR_NULL;
   }
   if (DialogGetStatus() != SCE_COMMON_DIALOG_STATUS_FINISHED) {
      return SCE_COMMON_DIALOG_ERROR_NOT_FINISHED;
   }
   result->result = dialog.result.result;
   result->button = dialog.result.button;
   return 0;
}

static SceInt32
DialogTerm(void)
{
   if (dialog.status == SCE_COMMON_DIALOG_STATUS_NONE) {
      return SCE_COMMON_DIALOG_ERROR_NOT_IN_USE;
   }
   if (DialogGetStatus() != SCE_COMMON_DIALOG_STATUS_FINISHED) {
      return SCE_COMMON_DIALOG_ERROR_NOT_FINISHED;
   }
   dialog.status = SCE_COMMON_DIALOG_STATUS_NONE;
   return 0;
}

static SceInt32
ImeOpen(SceImeParam *param)
{
   if (!param || !param->inputTextBuffer || !param->handler) {
      return SCE_IME_ERROR_INVALID_POINTER;
   }
   if (ime.open) {
      return SCE_IME_ERROR_ALREADY_OPENED;
   }
   uint32_t limit = Limit(param->maxTextLength);
   uint32_t length = Length(param->initialText, limit);
   ime.param = *param;
   ime.param.maxTextLength = limit;
   sceClibMemcpy(ime.text, param->initialText, length * sizeof(SceWChar16));
   ime.text[length] = 0;
   ime.request = Request(NULL, ime.text, limit, true);
   if (!ime.request) {
      return SCE_IME_ERROR_CONNECTION_FAILED;
   }
   ime.announced = false;
   ime.open = true;
   return 0;
}

static void
SendText(uint32_t id, uint32_t previous)
{
   SceImeEventData event;
   uint32_t length = Length(ime.text, MAX_TEXT);
   sceClibMemset(&event, 0, sizeof(event));
   event.id = id;
   event.param.text.preeditIndex = length;
   event.param.text.caretIndex = length;
   event.param.text.str = ime.param.inputTextBuffer;
   event.param.text.editLengthChange = (SceInt32)(length - previous);
   sceClibMemcpy(ime.param.inputTextBuffer, ime.text, (length + 1) * sizeof(SceWChar16));
   ime.param.handler(ime.param.arg, &event);
}

static SceInt32
ImeUpdate(void)
{
   if (!ime.open) {
      return SCE_IME_ERROR_NOT_OPENED;
   }
   if (!ime.announced) {
      SceImeEventData event;
      sceClibMemset(&event, 0, sizeof(event));
      event.id = SCE_IME_EVENT_OPEN;
      event.param.rect = KEYBOARD;
      ime.announced = true;
      ime.param.handler(ime.param.arg, &event);
      return 0;
   }
   uint32_t request = ime.request;
   uint32_t previous = Length(ime.text, MAX_TEXT);
   bool cancelled;
   if (!request || !Receive(request, ime.text, ime.param.maxTextLength, &cancelled)) {
      return 0;
   }
   ime.request = 0;
   if (!cancelled) {
      SendText(SCE_IME_EVENT_UPDATE_TEXT, previous);
   }
   if (ime.open && !ime.request) {
      SendText(cancelled ? SCE_IME_EVENT_PRESS_CLOSE : SCE_IME_EVENT_PRESS_ENTER, Length(ime.text, MAX_TEXT));
   }
   return 0;
}

static SceInt32
ImeSetText(const SceWChar16 *text, SceUInt32 length)
{
   if (!ime.open) {
      return SCE_IME_ERROR_NOT_OPENED;
   }
   if (!text) {
      return SCE_IME_ERROR_INVALID_POINTER;
   }
   length = Length(text, length < ime.param.maxTextLength ? length : ime.param.maxTextLength);
   sceClibMemcpy(ime.text, text, length * sizeof(SceWChar16));
   ime.text[length] = 0;
   if (!ime.request) {
      ime.request = Request(NULL, ime.text, ime.param.maxTextLength, true);
   }
   return 0;
}

static SceInt32
ImeSetGeometry(const void *geometry)
{
   return ime.open ? 0 : SCE_IME_ERROR_NOT_OPENED;
}

static SceInt32
ImeClose(void)
{
   if (!ime.open) {
      return SCE_IME_ERROR_NOT_OPENED;
   }
   ime.open = false;
   ime.request = 0;
   return 0;
}

static const Replacement REPLACEMENTS[] = {
   { 0x1E7043BF, DialogInit },
   { 0xCF0431FD, DialogGetStatus },
   { 0x594A220E, DialogAbort },
   { 0x2EB3D046, DialogGetResult },
   { 0x838A3AF4, DialogTerm },
   { 0x0E050613, ImeOpen },
   { 0x71D6898A, ImeUpdate },
   { 0xF3BD9A76, ImeSetText },
   { 0xD8342D2A, ImeSetGeometry },
   { 0x7B1EFAA5, ImeSetGeometry },
   { 0x889A8421, ImeClose },
};

int
module_start(SceSize size, const void *args)
{
   static SceUID modules[MAX_MODULES];
   static SceKernelModuleInfo info;
   SceSize count = MAX_MODULES;
   if (sceKernelGetModuleList(0xFF, modules, &count) < 0) {
      return SCE_KERNEL_START_FAILED;
   }
   for (uint32_t module = 0; module < count; module++) {
      info.size = sizeof(info);
      if (sceKernelGetModuleInfo(modules[module], &info) < 0) {
         continue;
      }
      for (uint32_t index = 0; index < sizeof(REPLACEMENTS) / sizeof(REPLACEMENTS[0]); index++) {
         uint32_t original;
         HookArgs hook = { sizeof(hook), info.module_name, 0xFFFFFFFF, REPLACEMENTS[index].nid, REPLACEMENTS[index].hook };
         taiHookFunctionImportForUser(&original, &hook);
      }
   }
   return SCE_KERNEL_START_SUCCESS;
}
