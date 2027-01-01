#include <algorithm>
#include <cassert>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <cwchar>
#include <limits>
#include <locale>
#define _countof(x) (sizeof(x) / sizeof(*x))
template <size_t N> void wcscpy_s(wchar_t (&s)[N], const wchar_t *src) {
    std::wcsncpy(s, src, N - 1);
    s[N - 1] = 0;
}
void inline wcscpy_s(wchar_t *s, size_t n, const wchar_t *src) {
    if (n) {
        std::wcsncpy(s, src, n - 1);
        s[n - 1] = 0;
    }
}
void inline strcpy_s(char *s, size_t n, const char *src) {
    if (n) {
        std::strncpy(s, src, n - 1);
        s[n - 1] = 0;
    }
}
#define sprintf_s snprintf
using std::abs;
