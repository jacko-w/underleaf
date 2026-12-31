#import <Foundation/Foundation.h>
#import <CoreServices/CoreServices.h>

// Writes the path of the app that opens web links. Returns false if there is none.
bool underleaf_default_browser(char *path, size_t size) {
    @autoreleasepool {
        NSURL *page = [NSURL URLWithString:@"https://www.overleaf.com"];
        NSURL *app = CFBridgingRelease(
            LSCopyDefaultApplicationURLForURL((__bridge CFURLRef)page, kLSRolesViewer, NULL));
        return app && [app getFileSystemRepresentation:path maxLength:size];
    }
}
