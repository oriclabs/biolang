package biolang

// The C interface (crates/bl-ffi/include/biolang.h), loaded at run time so
// a Go program builds without the library and finds it where it is told.
// Only this file touches native memory: every string the library returns is
// copied and freed in take, and every string passed in is freed after the
// call.

/*
#cgo linux LDFLAGS: -ldl
#include <stdint.h>
#include <stdlib.h>
#ifdef _WIN32
#include <windows.h>
#else
#include <dlfcn.h>
#endif

typedef uint64_t (*bl_open_fn)(void);
typedef int32_t (*bl_session_fn)(uint64_t);
typedef char *(*bl_one_fn)(uint64_t, const char *);
typedef char *(*bl_two_fn)(uint64_t, const char *, const char *);
typedef void (*bl_free_fn)(char *);
typedef const char *(*bl_version_fn)(void);
typedef uint32_t (*bl_interface_fn)(void);
typedef int32_t (*bl_release_fn)(uint64_t, uint64_t);

typedef struct {
	void *handle;
	bl_open_fn open;
	bl_session_fn close;
	bl_session_fn interrupt;
	bl_one_fn eval;
	bl_one_fn get;
	bl_two_fn call;
	bl_two_fn set;
	bl_free_fn free_string;
	bl_version_fn version;
	bl_interface_fn interface_version;
	// Optional: a library from before handles has none, and sends none out.
	bl_release_fn release;
	// Optional: a library from before 1.10 has no bl_register_package.
	bl_one_fn register_package;
} bl_api;

static void *bl_symbol(void *handle, const char *name) {
#ifdef _WIN32
	return (void *)GetProcAddress((HMODULE)handle, name);
#else
	return dlsym(handle, name);
#endif
}

// 0 when loaded; 1 when the library could not be opened; 2 when a
// function is missing from it.
static int bl_load(const char *path, bl_api *api) {
#ifdef _WIN32
	int size = MultiByteToWideChar(CP_UTF8, 0, path, -1, NULL, 0);
	wchar_t *wide = (wchar_t *)malloc(sizeof(wchar_t) * (size > 0 ? size : 1));
	if (!wide) return 1;
	MultiByteToWideChar(CP_UTF8, 0, path, -1, wide, size);
	api->handle = (void *)LoadLibraryW(wide);
	free(wide);
#else
	api->handle = dlopen(path, RTLD_NOW | RTLD_LOCAL);
#endif
	if (!api->handle) return 1;
	api->open = (bl_open_fn)bl_symbol(api->handle, "bl_session_open");
	api->close = (bl_session_fn)bl_symbol(api->handle, "bl_session_close");
	api->interrupt = (bl_session_fn)bl_symbol(api->handle, "bl_session_interrupt");
	api->eval = (bl_one_fn)bl_symbol(api->handle, "bl_eval");
	api->get = (bl_one_fn)bl_symbol(api->handle, "bl_get");
	api->call = (bl_two_fn)bl_symbol(api->handle, "bl_call");
	api->set = (bl_two_fn)bl_symbol(api->handle, "bl_set");
	api->free_string = (bl_free_fn)bl_symbol(api->handle, "bl_string_free");
	api->version = (bl_version_fn)bl_symbol(api->handle, "bl_version");
	api->interface_version = (bl_interface_fn)bl_symbol(api->handle, "bl_interface_version");
	api->release = (bl_release_fn)bl_symbol(api->handle, "bl_handle_release");
	api->register_package = (bl_one_fn)bl_symbol(api->handle, "bl_register_package");
	if (!api->open || !api->close || !api->interrupt || !api->eval || !api->get ||
	    !api->call || !api->set || !api->free_string || !api->version ||
	    !api->interface_version) {
		// Not the library this package speaks to: let it go again.
#ifdef _WIN32
		FreeLibrary((HMODULE)api->handle);
#else
		dlclose(api->handle);
#endif
		api->handle = NULL;
		return 2;
	}
	return 0;
}

// Go cannot call a C function pointer, so these do.
static uint64_t bl_c_open(bl_api *a) { return a->open(); }
static int32_t bl_c_close(bl_api *a, uint64_t s) { return a->close(s); }
static int32_t bl_c_interrupt(bl_api *a, uint64_t s) { return a->interrupt(s); }
static char *bl_c_eval(bl_api *a, uint64_t s, const char *x) { return a->eval(s, x); }
static char *bl_c_get(bl_api *a, uint64_t s, const char *x) { return a->get(s, x); }
static char *bl_c_call(bl_api *a, uint64_t s, const char *x, const char *y) { return a->call(s, x, y); }
static char *bl_c_set(bl_api *a, uint64_t s, const char *x, const char *y) { return a->set(s, x, y); }
static void bl_c_free(bl_api *a, char *x) { a->free_string(x); }
static const char *bl_c_version(bl_api *a) { return a->version(); }
static uint32_t bl_c_interface_version(bl_api *a) { return a->interface_version(); }
// -1, as for a handle the session does not have, when the library has no
// bl_handle_release.
static int32_t bl_c_release(bl_api *a, uint64_t s, uint64_t h) {
	return a->release ? a->release(s, h) : -1;
}
// NULL when the library has no bl_register_package.
static char *bl_c_register_package(bl_api *a, uint64_t s, const char *x) {
	return a->register_package ? a->register_package(s, x) : NULL;
}
*/
import "C"

import (
	"errors"
	"fmt"
	"unsafe"
)

type native struct {
	api *C.bl_api
}

func load(path string) (*native, error) {
	cpath := C.CString(path)
	defer C.free(unsafe.Pointer(cpath))
	// C memory, so Go's collector never moves or frees what C points at.
	api := (*C.bl_api)(C.calloc(1, C.size_t(unsafe.Sizeof(C.bl_api{}))))
	if api == nil {
		return nil, errors.New("biolang: out of memory")
	}
	switch C.bl_load(cpath, api) {
	case 0:
		return &native{api: api}, nil
	case 1:
		C.free(unsafe.Pointer(api))
		return nil, fmt.Errorf("biolang: cannot load %s", path)
	default:
		C.free(unsafe.Pointer(api))
		return nil, fmt.Errorf("biolang: %s is not the BioLang library (a function is missing)", path)
	}
}

func (n *native) take(result *C.char) (string, error) {
	if result == nil {
		return "", errors.New("biolang: the library returned no result")
	}
	defer C.bl_c_free(n.api, result)
	return C.GoString(result), nil
}

func (n *native) open() uint64             { return uint64(C.bl_c_open(n.api)) }
func (n *native) close(id uint64) bool     { return C.bl_c_close(n.api, C.uint64_t(id)) == 0 }
func (n *native) interrupt(id uint64) bool { return C.bl_c_interrupt(n.api, C.uint64_t(id)) == 0 }
func (n *native) version() string          { return C.GoString(C.bl_c_version(n.api)) }
func (n *native) interfaceVersion() int    { return int(C.bl_c_interface_version(n.api)) }
func (n *native) canRelease() bool         { return n.api.release != nil }
func (n *native) release(id, handle uint64) bool {
	return C.bl_c_release(n.api, C.uint64_t(id), C.uint64_t(handle)) == 0
}

func (n *native) eval(id uint64, source string) (string, error) {
	text := C.CString(source)
	defer C.free(unsafe.Pointer(text))
	return n.take(C.bl_c_eval(n.api, C.uint64_t(id), text))
}

// registerPackage is false when the library is older than bl_register_package.
func (n *native) canRegisterPackage() bool { return n.api.register_package != nil }

func (n *native) registerPackage(id uint64, bundle string) (string, error) {
	text := C.CString(bundle)
	defer C.free(unsafe.Pointer(text))
	return n.take(C.bl_c_register_package(n.api, C.uint64_t(id), text))
}

func (n *native) get(id uint64, name string) (string, error) {
	text := C.CString(name)
	defer C.free(unsafe.Pointer(text))
	return n.take(C.bl_c_get(n.api, C.uint64_t(id), text))
}

func (n *native) call(id uint64, function, arguments string) (string, error) {
	f, a := C.CString(function), C.CString(arguments)
	defer C.free(unsafe.Pointer(f))
	defer C.free(unsafe.Pointer(a))
	return n.take(C.bl_c_call(n.api, C.uint64_t(id), f, a))
}

func (n *native) set(id uint64, name, value string) (string, error) {
	k, v := C.CString(name), C.CString(value)
	defer C.free(unsafe.Pointer(k))
	defer C.free(unsafe.Pointer(v))
	return n.take(C.bl_c_set(n.api, C.uint64_t(id), k, v))
}
