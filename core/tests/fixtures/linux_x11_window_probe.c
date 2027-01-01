// SPDX-License-Identifier: GPL-3.0-only
// Local X11 smoke: verify a mapped, non-empty window by exact title.
#include <X11/Xlib.h>
#include <stdio.h>
#include <string.h>
static int visible(Display *d, Window w, const char *title, unsigned depth) {
    if (depth > 8) return 0;
    char *name = NULL;
    XWindowAttributes attr;
    if (XFetchName(d, w, &name) && name != NULL) {
        int found = strcmp(name, title) == 0 && XGetWindowAttributes(d, w, &attr)
            && attr.map_state == IsViewable && attr.width > 0 && attr.height > 0;
        XFree(name);
        if (found) {
            printf("MAPPED_X11_WINDOW title=%s size=%dx%d\n", title, attr.width, attr.height);
            return 1;
        }
    }
    Window root, parent, *children = NULL;
    unsigned count = 0;
    if (!XQueryTree(d, w, &root, &parent, &children, &count)) return 0;
    int found = 0;
    for (unsigned i = 0; i < count && !found; ++i)
        found = visible(d, children[i], title, depth+1);
    if (children) XFree(children);
    return found;
}
int main(int argc, char **argv) {
    if (argc != 2) return 2;
    Display *d = XOpenDisplay(NULL);
    if (!d) return 3;
    int found = visible(d, DefaultRootWindow(d), argv[1], 0);
    XCloseDisplay(d);
    return found ? 0 : 1;
}
