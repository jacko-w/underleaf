#import <Cocoa/Cocoa.h>
#import <objc/runtime.h>

// WebKit owns input and accessibility, including the button under the front glass.
@interface UnderleafSurface : NSView
@end

@implementation UnderleafSurface
- (NSView *)hitTest:(NSPoint)point { return nil; }
@end

@interface UnderleafBackdrop : UnderleafSurface
@property(nonatomic, strong) UnderleafSurface *clearOverlay;
@property(nonatomic) BOOL forest;
@end

@implementation UnderleafBackdrop
- (BOOL)isOpaque { return YES; }
- (void)removeFromSuperview {
    [self.clearOverlay removeFromSuperview];
    [super removeFromSuperview];
}
- (void)drawRect:(NSRect)rect {
    NSColor *canvas = self.forest
        ? [NSColor colorWithSRGBRed:23/255.0 green:39/255.0 blue:33/255.0 alpha:1]
        : NSColor.whiteColor;
    [canvas setFill];
    NSRectFill(rect);
}
@end

static char backdropKey;

#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
// Match the Layers accent (#365b40) without a second tint in WebKit.
static NSColor *layerTint(CGFloat alpha) {
    return [NSColor colorWithSRGBRed:54/255.0 green:91/255.0 blue:64/255.0 alpha:alpha];
}

// The button must sample the actual PDF, including its moving page edges.
// Fade the material independently so page edges remain visible behind the label.
API_AVAILABLE(macos(26.0))
static void updateClear(UnderleafBackdrop *back, NSView *web, const double *frame, CGFloat scale) {
    if (!frame) {
        [back.clearOverlay removeFromSuperview];
        back.clearOverlay = nil;
        return;
    }
    NSRect rect = NSMakeRect(frame[0]*scale, frame[1]*scale, frame[2]*scale, frame[3]*scale);
    NSRect position = [web.superview convertRect:rect fromView:back];
    UnderleafSurface *overlay = back.clearOverlay;
    if (overlay && NSEqualRects(overlay.frame, position)) return;
    if (!overlay) {
        overlay = [[UnderleafSurface alloc] initWithFrame:position];
        overlay.appearance = back.appearance;
        overlay.clipsToBounds = NO;
        [overlay setAccessibilityElement:NO];
        NSGlassEffectView *glass = [[NSGlassEffectView alloc] initWithFrame:overlay.bounds];
        glass.style = NSGlassEffectViewStyleClear;
        glass.alphaValue = 0.62;
        NSTextField *label = [NSTextField labelWithString:@"Clear desk"];
        if (back.forest) {
            label.textColor = NSColor.whiteColor;
            glass.tintColor = [NSColor colorWithSRGBRed:0.02 green:0.18 blue:0.1 alpha:0.9];
            glass.alphaValue = 0.78;
        } else {
            label.textColor = [NSColor colorWithSRGBRed:0.02 green:0.19 blue:0.1 alpha:1];
        }
        [label setAccessibilityElement:NO];
        [overlay addSubview:glass];
        [overlay addSubview:label];
        [web.superview addSubview:overlay positioned:NSWindowAbove relativeTo:web];
        back.clearOverlay = overlay;
    }
    overlay.frame = position;
    NSGlassEffectView *glass = (NSGlassEffectView *)overlay.subviews.firstObject;
    glass.frame = overlay.bounds;
    glass.cornerRadius = frame[4]*scale;
    NSTextField *label = (NSTextField *)overlay.subviews.lastObject;
    label.font = [NSFont systemFontOfSize:13*scale weight:NSFontWeightMedium];
    [label sizeToFit];
    [label setFrameOrigin:NSMakePoint((NSWidth(rect)-NSWidth(label.frame))/2,
                                     (NSHeight(rect)-NSHeight(label.frame))/2)];
}
#endif

bool underleaf_glass(void *view, double width, bool dark, const double frames[][5], size_t count, const double *clear) {
#if __MAC_OS_X_VERSION_MAX_ALLOWED >= 260000
    if (@available(macOS 26.0, *)) {
        NSView *web = (__bridge NSView *)view;
        if (!NSThread.isMainThread || !web.window || !web.superview) return false;
        UnderleafBackdrop *back = objc_getAssociatedObject(web, &backdropKey);
        @try {
            if (!count || NSWorkspace.sharedWorkspace.accessibilityDisplayShouldReduceTransparency) {
                [back removeFromSuperview];
                objc_setAssociatedObject(web, &backdropKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
                return false;
            }
            if (back && back.forest != dark) {
                [back removeFromSuperview];
                back = nil;
            }
            if (!back) {
                back = [[UnderleafBackdrop alloc] initWithFrame:web.frame];
                back.autoresizingMask = NSViewWidthSizable | NSViewHeightSizable;
                back.forest = dark;
                back.appearance = [NSAppearance appearanceNamed:dark ? NSAppearanceNameDarkAqua : NSAppearanceNameAqua];
                [web.superview addSubview:back positioned:NSWindowBelow relativeTo:web];
                objc_setAssociatedObject(web, &backdropKey, back, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
            }
            // Anchor both views to the bottom of the content area. The web view
            // can extend under the title bar while the CSS viewport starts below it.
            NSRect content = [web.superview convertRect:web.window.contentLayoutRect fromView:nil];
            NSRect target = NSIntersectionRect(web.frame, content);
            if (!NSEqualRects(back.frame, target)) back.frame = target;
            const CGFloat scale = NSWidth(back.bounds) / width;
            while (back.subviews.count > count) [back.subviews.lastObject removeFromSuperview];
            for (size_t i = 0; i < count; ++i) {
                const double *r = frames[i];
                NSRect rect = NSMakeRect(r[0]*scale, r[1]*scale, r[2]*scale, r[3]*scale);
                NSGlassEffectView *glass;
                if (i < back.subviews.count) {
                    glass = (NSGlassEffectView *)back.subviews[i];
                } else {
                    glass = [[NSGlassEffectView alloc] initWithFrame:rect];
                    glass.style = NSGlassEffectViewStyleClear;
                    glass.tintColor = layerTint(dark ? 0.27 : 0.09);
                    [back addSubview:glass];
                }
                if (!NSEqualRects(glass.frame, rect)) glass.frame = rect;
                CGFloat radius = r[4]*scale;
                if (glass.cornerRadius != radius) glass.cornerRadius = radius;
            }
            updateClear(back, web, clear, scale);
            return true;
        } @catch (NSException *exception) {
            [back removeFromSuperview];
            objc_setAssociatedObject(web, &backdropKey, nil, OBJC_ASSOCIATION_RETAIN_NONATOMIC);
        }
    }
#endif
    return false;
}
