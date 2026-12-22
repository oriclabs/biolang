#include "BioLangModule.h"

#include <cstdint>
#include <thread>
#include <utility>

#ifndef BIOLANG_UNAVAILABLE
#include "biolang.h"
#endif

namespace facebook::react {

namespace {

#ifdef BIOLANG_UNAVAILABLE
// Built for an Android ABI the package carries no engine for (x86): every
// call fails, the way the engine fails, rather than the app not building.
const char *const kUnavailable =
    R"({"ok":false,"error":{"kind":"Unavailable","message":"BioLang has no engine for this processor (x86); use an arm64 or x86_64 device or emulator"},"output":""})";
#endif

uint64_t sessionId(double session) {
  return session > 0 ? static_cast<uint64_t>(session) : 0;
}

#ifndef BIOLANG_UNAVAILABLE
// Copies a string the library returned, then frees it.
std::string take(char *text) {
  if (text == nullptr) {
    return R"({"ok":false,"error":{"kind":"Error","message":"the BioLang library returned no result"},"output":""})";
  }
  std::string copy(text);
  bl_string_free(text);
  return copy;
}
#endif

std::string runEval(uint64_t session, const std::string &source) {
#ifdef BIOLANG_UNAVAILABLE
  return kUnavailable;
#else
  return take(bl_eval(session, source.c_str()));
#endif
}

std::string runCall(uint64_t session, const std::string &name, const std::string &args) {
#ifdef BIOLANG_UNAVAILABLE
  return kUnavailable;
#else
  return take(bl_call(session, name.c_str(), args.c_str()));
#endif
}

} // namespace

BioLangModule::BioLangModule(std::shared_ptr<CallInvoker> jsInvoker)
    : NativeBioLangCxxSpec(std::move(jsInvoker)) {}

std::string BioLangModule::version(jsi::Runtime &) {
#ifdef BIOLANG_UNAVAILABLE
  return "";
#else
  return bl_version();
#endif
}

double BioLangModule::interfaceVersion(jsi::Runtime &) {
#ifdef BIOLANG_UNAVAILABLE
  return 0;
#else
  return static_cast<double>(bl_interface_version());
#endif
}

double BioLangModule::open(jsi::Runtime &) {
#ifdef BIOLANG_UNAVAILABLE
  return 0;
#else
  // Session numbers count up from 1, far below 2^53.
  return static_cast<double>(bl_session_open());
#endif
}

double BioLangModule::close(jsi::Runtime &, double session) {
#ifdef BIOLANG_UNAVAILABLE
  return -1;
#else
  return bl_session_close(sessionId(session));
#endif
}

std::string BioLangModule::evaluate(jsi::Runtime &, double session, std::string source) {
  return runEval(sessionId(session), source);
}

std::string BioLangModule::callFunction(jsi::Runtime &, double session, std::string name, std::string args) {
  return runCall(sessionId(session), name, args);
}

std::string BioLangModule::getVariable(jsi::Runtime &, double session, std::string name) {
#ifdef BIOLANG_UNAVAILABLE
  return kUnavailable;
#else
  return take(bl_get(sessionId(session), name.c_str()));
#endif
}

std::string BioLangModule::registerPackage(jsi::Runtime &, double session, std::string bundle) {
#ifdef BIOLANG_UNAVAILABLE
  return kUnavailable;
#else
  return take(bl_register_package(sessionId(session), bundle.c_str()));
#endif
}

std::string BioLangModule::setVariable(jsi::Runtime &, double session, std::string name, std::string value) {
#ifdef BIOLANG_UNAVAILABLE
  return kUnavailable;
#else
  return take(bl_set(sessionId(session), name.c_str(), value.c_str()));
#endif
}

// The async calls run on a thread of their own, so the JavaScript thread
// stays free (to call interrupt(), say); the promise settles on the
// JavaScript thread. A session's calls take turns inside the engine.
AsyncPromise<std::string> BioLangModule::evaluateAsync(jsi::Runtime &rt, double session, std::string source) {
  AsyncPromise<std::string> promise(rt, jsInvoker_);
  std::thread([promise, id = sessionId(session), source = std::move(source)]() mutable {
    promise.resolve(runEval(id, source));
  }).detach();
  return promise;
}

AsyncPromise<std::string> BioLangModule::callFunctionAsync(
    jsi::Runtime &rt,
    double session,
    std::string name,
    std::string args) {
  AsyncPromise<std::string> promise(rt, jsInvoker_);
  std::thread([promise, id = sessionId(session), name = std::move(name), args = std::move(args)]() mutable {
    promise.resolve(runCall(id, name, args));
  }).detach();
  return promise;
}

double BioLangModule::interrupt(jsi::Runtime &, double session) {
#ifdef BIOLANG_UNAVAILABLE
  return -1;
#else
  return bl_session_interrupt(sessionId(session));
#endif
}

double BioLangModule::releaseHandle(jsi::Runtime &, double session, double handle) {
#ifdef BIOLANG_UNAVAILABLE
  return -1;
#else
  // Handles count up from 1 in each session, as session numbers do.
  return handle > 0 ? bl_handle_release(sessionId(session), static_cast<uint64_t>(handle)) : -1;
#endif
}

} // namespace facebook::react
