#include <cstdio>
#include <unistd.h>

struct Counter {
    virtual int value(int x);
    virtual ~Counter() = default;
};

int Counter::value(int x) { return x; }

extern "C" __attribute__((noinline)) int polymer_add(int a, int b) { return a + b; }

int main() {
    Counter *volatile counter = new Counter();
    for (int attempt = 0; attempt < 500; attempt++) {
        if (polymer_add(1, 2) == 103 && counter->value(1) == 42) {
            puts("hooked");
            return 0;
        }
        usleep(10000);
    }
    return 1;
}
