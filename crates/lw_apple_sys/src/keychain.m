#import <Foundation/Foundation.h>
#import <Security/Security.h>
#import <TargetConditionals.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#if TARGET_OS_OSX
@interface LWKeychainLock : NSObject
@end
@implementation LWKeychainLock
@end

static OSStatus copy_password(NSDictionary *query, int allow_prompt, CFTypeRef *result) {
    // The file-based Keychain ignores the SecItem no-UI query flag.
    @synchronized (LWKeychainLock.class) {
        if (allow_prompt) return SecItemCopyMatching((__bridge CFDictionaryRef)query, result);
#pragma clang diagnostic push
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
        Boolean allowed = false;
        OSStatus status = SecKeychainGetUserInteractionAllowed(&allowed);
        if (status != errSecSuccess) return status;
        if (allowed) {
            status = SecKeychainSetUserInteractionAllowed(false);
            if (status != errSecSuccess) return status;
        }
        status = SecItemCopyMatching((__bridge CFDictionaryRef)query, result);
        if (allowed) SecKeychainSetUserInteractionAllowed(true);
        return status;
#pragma clang diagnostic pop
    }
}
#endif

static NSMutableDictionary *password_query(const char *service, const char *account) {
    return [@{
        (__bridge id)kSecClass: (__bridge id)kSecClassGenericPassword,
        (__bridge id)kSecAttrService: @(service),
        (__bridge id)kSecAttrAccount: @(account),
#if !TARGET_OS_OSX
        (__bridge id)kSecUseDataProtectionKeychain: @YES,
#endif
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
#if TARGET_OS_OSX
        // The file-based Keychain's SecItemUpdate ignores a zero-length replacement.
        // The generic-password API updates the data in place, preserving the item's ACL.
        @synchronized (LWKeychainLock.class) {
            size_t serviceLength = strlen(service), accountLength = strlen(account), size = strlen(secret);
            if (serviceLength > UINT_MAX || accountLength > UINT_MAX || size > UINT_MAX) return checked(errSecParam, error);
            #pragma clang diagnostic push
            #pragma clang diagnostic ignored "-Wdeprecated-declarations"
            SecKeychainItemRef existing = NULL;
            OSStatus status = SecKeychainFindGenericPassword(NULL, (UInt32)serviceLength, service, (UInt32)accountLength, account, NULL, NULL, &existing);
            if (status == errSecItemNotFound) {
                status = SecKeychainAddGenericPassword(NULL, (UInt32)serviceLength, service, (UInt32)accountLength, account, (UInt32)size, secret, NULL);
            } else if (status == errSecSuccess) {
                status = SecKeychainItemModifyAttributesAndData(existing, NULL, (UInt32)size, secret);
                CFRelease(existing);
            }
            #pragma clang diagnostic pop
            return checked(status, error);
        }
#else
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
#endif
    }
}

int lw_keychain_load(const char *service, const char *account, int allow_prompt, char **secret, char **error) {
    @autoreleasepool {
        NSMutableDictionary *query = password_query(service, account);
        query[(__bridge id)kSecReturnData] = @YES;
        CFTypeRef result = NULL;
#if TARGET_OS_OSX
        OSStatus status = copy_password(query, allow_prompt, &result);
#else
        #pragma clang diagnostic push
        #pragma clang diagnostic ignored "-Wdeprecated-declarations"
        if (!allow_prompt) query[(__bridge id)kSecUseAuthenticationUI] = (__bridge id)kSecUseAuthenticationUIFail;
        #pragma clang diagnostic pop
        OSStatus status = SecItemCopyMatching((__bridge CFDictionaryRef)query, &result);
#endif
        NSData *data = CFBridgingRelease(result);
        if (status == errSecItemNotFound) return 1;
        if (!allow_prompt && (status == errSecInteractionNotAllowed ||
                              status == errSecInteractionRequired || status == errSecAuthFailed)) {
            return fail(error, @"Keychain access required. Rescan to authorize access.");
        }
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
#if TARGET_OS_OSX
        @synchronized (LWKeychainLock.class) {
#endif
        OSStatus status = SecItemDelete((__bridge CFDictionaryRef)password_query(service, account));
        return status == errSecItemNotFound ? 1 : checked(status, error);
#if TARGET_OS_OSX
        }
#endif
    }
}
