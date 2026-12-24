#include <math.h>
#include <stdio.h>

int main(void) {
    volatile double a = 3.0;
    volatile double b = 4.0;
    printf("%d\n", (int)hypot(a, b));
    return 0;
}
