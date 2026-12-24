#import <Foundation/Foundation.h>
#include <errno.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>

typedef struct {
    unsigned char *body;
    uint64_t size;
} LWHTTPResult;

static NSString *system_error(void) { return @(strerror(errno)); }

static int fail(char **error, NSString *message) {
    if (error) *error = strdup((message ?: @"HTTPS request failed").UTF8String);
    return 0;
}

@interface LWHTTPTransfer : NSObject <NSURLSessionDataDelegate>
@property (nonatomic) int output;
@property (nonatomic) size_t limit;
@property (nonatomic, strong) NSMutableData *body;
@property (nonatomic, strong) NSString *error;
@property (nonatomic, strong) dispatch_semaphore_t finished;
@property uint64_t bytes;
/// No answer from the server: a later attempt can succeed.
@property (nonatomic) BOOL unreachable;
@end

@implementation LWHTTPTransfer
- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task
    willPerformHTTPRedirection:(NSHTTPURLResponse *)response newRequest:(NSURLRequest *)request
    completionHandler:(void (^)(NSURLRequest *))completionHandler {
    completionHandler(nil);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task
    didReceiveResponse:(NSURLResponse *)response completionHandler:(void (^)(NSURLSessionResponseDisposition))completionHandler {
    NSInteger status = [response isKindOfClass:NSHTTPURLResponse.class] ? ((NSHTTPURLResponse *)response).statusCode : 0;
    if (status != 200) {
        self.error = status ? [NSString stringWithFormat:@"HTTP status %ld", (long)status] : @"Expected an HTTP response";
        completionHandler(NSURLSessionResponseCancel);
        return;
    }
    completionHandler(NSURLSessionResponseAllow);
}

- (void)URLSession:(NSURLSession *)session dataTask:(NSURLSessionDataTask *)task didReceiveData:(NSData *)data {
    if (self.error) return;
    if (self.output < 0) {
        if (data.length > self.limit - self.body.length) {
            self.error = @"HTTPS response exceeds the byte limit";
            [task cancel];
            return;
        }
        [self.body appendData:data];
    } else {
        const unsigned char *bytes = data.bytes;
        for (size_t offset = 0; offset < data.length;) {
            ssize_t written = write(self.output, bytes + offset, data.length - offset);
            if (written < 0 && errno == EINTR) continue;
            if (written <= 0) {
                self.error = written ? system_error() : @"HTTPS download write made no progress";
                [task cancel];
                return;
            }
            offset += (size_t)written;
        }
        self.bytes += data.length;
    }
}

- (void)URLSession:(NSURLSession *)session task:(NSURLSessionTask *)task didCompleteWithError:(NSError *)error {
    if (!self.error) {
        self.error = error.localizedDescription;
        if ([error.domain isEqualToString:NSURLErrorDomain]) switch (error.code) {
            case NSURLErrorTimedOut: case NSURLErrorCannotFindHost: case NSURLErrorCannotConnectToHost:
            case NSURLErrorDNSLookupFailed: case NSURLErrorNetworkConnectionLost: case NSURLErrorNotConnectedToInternet:
                self.unreachable = YES;
        }
    }
    dispatch_semaphore_signal(self.finished);
}
@end

#ifdef LW_INTEROP_TEST
// Offline URL loading fixture, available only to the native-services diagnostic build.
@interface LWHTTPFixture : NSURLProtocol
@end

@implementation LWHTTPFixture
+ (BOOL)canInitWithRequest:(NSURLRequest *)request { return [request.URL.host isEqualToString:@"localwave.invalid"]; }
+ (NSURLRequest *)canonicalRequestForRequest:(NSURLRequest *)request { return request; }
- (void)startLoading {
    NSURL *url = self.request.URL;
    if ([url.path isEqualToString:@"/error"]) {
        [self.client URLProtocol:self didFailWithError:[NSError errorWithDomain:NSURLErrorDomain code:NSURLErrorCannotConnectToHost userInfo:@{NSLocalizedDescriptionKey: @"Fixture transport failure"}]];
        return;
    }
    NSInteger status = [url.path isEqualToString:@"/missing"] ? 404 : 200;
    NSHTTPURLResponse *response = [[NSHTTPURLResponse alloc] initWithURL:url statusCode:status HTTPVersion:@"HTTP/1.1" headerFields:nil];
    [self.client URLProtocol:self didReceiveResponse:response cacheStoragePolicy:NSURLCacheStorageNotAllowed];
    if (![url.path isEqualToString:@"/empty"]) {
        [self.client URLProtocol:self didLoadData:[@"abc" dataUsingEncoding:NSUTF8StringEncoding]];
        [self.client URLProtocol:self didLoadData:[@"def" dataUsingEncoding:NSUTF8StringEncoding]];
    }
    [self.client URLProtocolDidFinishLoading:self];
}
- (void)stopLoading {}
@end
#endif

static int receive(NSURL *url, int output, size_t limit, int (*cancelled)(void *), int (*progress)(void *, uint64_t), void *user, LWHTTPResult *result, char **error) {
    NSURLSessionConfiguration *configuration = NSURLSessionConfiguration.ephemeralSessionConfiguration;
    configuration.HTTPCookieStorage = nil;
    configuration.HTTPShouldSetCookies = NO;
    configuration.URLCache = nil;
    configuration.URLCredentialStorage = nil;
    configuration.timeoutIntervalForRequest = 20; // without a byte; a sleeping server must not look like a slow one
#ifdef LW_INTEROP_TEST
    configuration.protocolClasses = @[LWHTTPFixture.class];
#endif
    LWHTTPTransfer *transfer = [LWHTTPTransfer new];
    transfer.output = output;
    transfer.limit = limit;
    if (output < 0) transfer.body = [NSMutableData data];
    transfer.finished = dispatch_semaphore_create(0);
    NSURLSession *session = [NSURLSession sessionWithConfiguration:configuration delegate:transfer delegateQueue:nil];
    NSURLSessionDataTask *task = [session dataTaskWithURL:url];
    [task resume];

    uint64_t reported = 0;
    // Wait for the serial delegate to finish before the worker closes the file or reads the body.
    while (dispatch_semaphore_wait(transfer.finished, dispatch_time(DISPATCH_TIME_NOW, 50 * NSEC_PER_MSEC))) {
        if (!cancelled(user)) {
            uint64_t bytes = transfer.bytes;
            if (bytes == reported || progress(user, bytes)) {
                reported = bytes;
                continue;
            }
        }
        [task cancel];
        dispatch_semaphore_wait(transfer.finished, DISPATCH_TIME_FOREVER);
        break;
    }
    [session finishTasksAndInvalidate];
    if (cancelled(user)) {
        fail(error, @"HTTPS request cancelled");
        return -1;
    }
    if (transfer.error) {
        fail(error, transfer.error);
        return transfer.unreachable ? -3 : 0;
    }
    if (output >= 0) {
        result->size = transfer.bytes;
        if ((reported != result->size || !reported) && !progress(user, result->size)) {
            return fail(error, @"HTTPS progress callback failed");
        }
    } else if (transfer.body.length) {
        result->size = transfer.body.length;
        result->body = malloc(transfer.body.length);
        if (!result->body) return fail(error, @"Could not allocate HTTPS response");
        memcpy(result->body, transfer.body.bytes, transfer.body.length);
    }
    return 1;
}

int lw_http_get(const char *text, size_t maxBytes, const char *destination, char *temporary, int (*cancelled)(void *), int (*progress)(void *, uint64_t), void *user, LWHTTPResult *result, char **error) {
    @autoreleasepool {
        NSURL *url = [NSURL URLWithString:@(text) encodingInvalidCharacters:NO];
        if (!url.scheme || [url.scheme caseInsensitiveCompare:@"https"] != NSOrderedSame || !url.host.length) {
            fail(error, @"Expected an absolute HTTPS URL");
            return -2;
        }
        if (!destination) return receive(url, -1, maxBytes, cancelled, progress, user, result, error);

        int output = mkstemp(temporary);
        if (output < 0) return fail(error, system_error());
        @try {
            int status = receive(url, output, maxBytes, cancelled, progress, user, result, error);
            if (status != 1) return status;
            int fd = output;
            output = -1;
            if (close(fd)) return fail(error, system_error());
            if (cancelled(user)) {
                fail(error, @"HTTPS request cancelled");
                return -1;
            }
            if (rename(temporary, destination)) return fail(error, system_error());
            temporary[0] = '\0';
            return 1;
        } @finally {
            if (output >= 0) close(output);
            if (temporary[0]) unlink(temporary);
        }
    }
}
