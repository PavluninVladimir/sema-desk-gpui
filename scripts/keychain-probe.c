// A disposable file keychain only. Never open the user's login keychain.
#include <Security/Security.h>
#include <stdio.h>
#include <string.h>

#ifdef VERSION
const char *version = VERSION;
#endif
static int check(OSStatus status, const char *what) {
    if (status) fprintf(stderr, "%s: %d\n", what, (int)status);
    return status != errSecSuccess;
}

int main(int argc, char **argv) {
    if (argc != 3 || check(SecKeychainSetUserInteractionAllowed(false), "no UI")) return 1;
    SecKeychainRef keychain = NULL;
    const char *password = "test-only", *sample = "fixture";
    if (!strcmp(argv[1], "write")) {
        if (check(SecKeychainCreate(argv[2], strlen(password), password, false, NULL, &keychain), "create")) return 1;
        return check(SecKeychainAddGenericPassword(keychain, 9, "Desk test", 5, "local", strlen(sample), sample, NULL), "add");
    }
    if (check(SecKeychainOpen(argv[2], &keychain), "open") ||
        check(SecKeychainUnlock(keychain, strlen(password), password, true), "unlock")) return 1;
    UInt32 size = 0;
    void *result = NULL;
    OSStatus status = SecKeychainFindGenericPassword(keychain, 9, "Desk test", 5, "local", &size, &result, NULL);
    if (!strcmp(argv[1], "deny")) return status == errSecInteractionNotAllowed || status == errSecAuthFailed ? 0 : 1;
    return check(status, "read") || size != strlen(sample) || memcmp(result, sample, size);
}
