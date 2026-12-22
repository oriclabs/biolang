// The BioLang TurboModule: one C++ implementation for iOS and Android,
// calling the engine's C interface (biolang.h). Every result is the C
// library's JSON text; the JavaScript side (src/wire.ts) reads it.
#pragma once

#include <BioLangSpecJSI.h>

#include <memory>
#include <string>

namespace facebook::react {

class BioLangModule : public NativeBioLangCxxSpec<BioLangModule> {
 public:
  explicit BioLangModule(std::shared_ptr<CallInvoker> jsInvoker);

  std::string version(jsi::Runtime &rt);
  double interfaceVersion(jsi::Runtime &rt);
  double open(jsi::Runtime &rt);
  double close(jsi::Runtime &rt, double session);
  std::string evaluate(jsi::Runtime &rt, double session, std::string source);
  std::string callFunction(jsi::Runtime &rt, double session, std::string name, std::string args);
  std::string getVariable(jsi::Runtime &rt, double session, std::string name);
  std::string registerPackage(jsi::Runtime &rt, double session, std::string bundle);
  std::string setVariable(jsi::Runtime &rt, double session, std::string name, std::string value);
  AsyncPromise<std::string> evaluateAsync(jsi::Runtime &rt, double session, std::string source);
  AsyncPromise<std::string> callFunctionAsync(jsi::Runtime &rt, double session, std::string name, std::string args);
  double interrupt(jsi::Runtime &rt, double session);
  double releaseHandle(jsi::Runtime &rt, double session, double handle);
};

} // namespace facebook::react
