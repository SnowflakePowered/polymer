#include <stdarg.h>

void polymer_rumble_levels(va_list args, int levels[3]) {
    va_list copy;
    va_copy(copy, args);
    for (int i = 0; i < 3; ++i)
        levels[i] = va_arg(copy, int);
    va_end(copy);
}
