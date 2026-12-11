// Registers the C++ TurboModule (cpp/BioLangModule.cpp) with React Native on
// iOS when the app loads. (Android registers it through autolinking:
// react-native.config.js.)
#import <Foundation/Foundation.h>
#import <ReactCommon/CxxTurboModuleUtils.h>

#import "BioLangModule.h"

@interface BioLangOnLoad : NSObject
@end

@implementation BioLangOnLoad

using namespace facebook::react;

+ (void)load
{
  registerCxxModuleToGlobalModuleMap(
      std::string(BioLangModule::kModuleName),
      [](std::shared_ptr<CallInvoker> jsInvoker) { return std::make_shared<BioLangModule>(jsInvoker); });
}

@end
