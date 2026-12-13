#import <Foundation/Foundation.h>
#import <Security/Security.h>
#include <stdlib.h>
#include <string.h>

static NSMutableDictionary *password_query(const char *service, const char *account) {
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: @(service),
        (__bridge id)kSecAttrAccount: @(account),
        (__bridge id)kSecUseDataProtectionKeychain: @YES,
    } mutableCopy];
}

static int fail(char **error, NSString *message) {
    if (error) *error = strdup(message.UTF8String);
    return 0;
}

static int checked(OSStatus status, char **error) {
    if (status == errSecSuccess) return 1;
    NSString *message = CFBridgingRelease(SecCopyErrorMessageString(status, NULL));
    return fail(error, [NSString stringWithFormat:@"Keychain (%d): %@", (int)status, message ?: @"Unknown error"]);
}

int lw_keychain_store(const char *service, const char *account, const char *secret, char **error) {
    @autoreleasepool {
        NSMutableDictionary *query = password_query(service, account);
        NSDictionary *attributes = @{
            (__bridge id)kSecValueData: [NSData dataWithBytes:secret length:strlen(secret)],
            (__bridge id)kSecAttrAccessible: (__bridge id)kSecAttrAccessibleAfterFirstUnlock,
        };
        NSMutableDictionary *item = [query mutableCopy];
        [item addEntriesFromDictionary:attributes];
        OSStatus status = SecItemAdd((__bridge CFDictionaryRef)item, NULL);
        if (status == errSecDuplicateItem) {
            status = SecItemUpdate((__bridge CFDictionaryRef)query, (__bridge CFDictionaryRef)attributes);
        }
        return checked(status, error);
    }
}

int lw_keychain_load(const char *service, const char *account, char **secret, char **error) {
    @autoreleasepool {
        NSMutableDictionary *query = password_query(service, account);
        query[(__bridge id)kSecReturnData] = @YES;
        CFTypeRef result = NULL;
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
        NSData *data = CFBridgingRelease(result);
        if (status == errSecItemNotFound) return 1;
        if (status != errSecSuccess) return checked(status, error);
        if (![data isKindOfClass:NSData.class] || (data.length && memchr(data.bytes, 0, data.length))) {
            return fail(error, @"Invalid Keychain secret data");
        }
        *secret = data.length ? strndup(data.bytes, data.length) : strdup("");
        if (!*secret) return fail(error, @"Could not allocate Keychain secret");
        return 1;
    }
}

int lw_keychain_delete(const char *service, const char *account, char **error) {
    @autoreleasepool {
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)password_query(service, account));
        return status == errSecItemNotFound ? 1 : checked(status, error);
    }
}
