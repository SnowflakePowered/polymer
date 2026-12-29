#include <SDL3/SDL.h>
#include <stdio.h>
#include <string.h>

static Uint32 SDLCALL stop_wait(void *data, SDL_TimerID id, Uint32 interval) {
    SDL_Event event = { .type = SDL_EVENT_QUIT };
    SDL_PushEvent(&event);
    return 0;
}

static bool wait_for_button(bool pressed) {
    SDL_Event event;
    while (pressed ? SDL_WaitEvent(&event) : SDL_WaitEventTimeout(&event, 2500)) {
        if (event.type == SDL_EVENT_QUIT || event.type >= SDL_EVENT_USER) return false;
        if (event.type == (pressed ? SDL_EVENT_JOYSTICK_BUTTON_DOWN : SDL_EVENT_JOYSTICK_BUTTON_UP)
            && event.jbutton.button == 0) return true;
    }
    return false;
}

int main(void) {
    if (!SDL_Init(SDL_INIT_GAMEPAD)) return 1;
    SDL_Gamepad *pad = NULL;
    Uint64 deadline = SDL_GetTicks() + 10000;
    while (SDL_GetTicks() < deadline) {
        int count = 0;
        SDL_JoystickID *ids = SDL_GetGamepads(&count);
        if (!pad && count == 1) pad = SDL_OpenGamepad(ids[0]);
        SDL_free(ids);
        if (pad) {
            if (strcmp(SDL_GetGamepadName(pad), "Polymer Virtual Gamepad")) return 2;
            SDL_UpdateGamepads();
            SDL_Joystick *joystick = SDL_GetGamepadJoystick(pad);
            if (SDL_GetJoystickButton(joystick, 0) &&
                SDL_GetJoystickAxis(joystick, 6) > 0 &&
                SDL_GetJoystickAxis(joystick, 7) < 0) {
                SDL_FlushEvents(SDL_EVENT_FIRST, SDL_EVENT_LAST);
                SDL_TimerID timer = SDL_AddTimer(5000, stop_wait, NULL);
                if (!timer || !SDL_RumbleGamepad(pad, 123, 456, 70)) return 3;
                if (!wait_for_button(false)) return 5;
                if (!wait_for_button(true)) return 6;
                SDL_RemoveTimer(timer);
                SDL_CloseGamepad(pad);
                SDL_Quit();
                puts("virtual controller received buttons and mouse axes and sent rumble");
                return 0;
            }
        }
        SDL_Delay(10);
    }
    fprintf(stderr, "No virtual controller input: %s\n", SDL_GetError());
    return 4;
}
