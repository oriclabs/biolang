package dev.biolang.reactnative;

import androidx.annotation.NonNull;
import androidx.annotation.Nullable;

import com.facebook.react.BaseReactPackage;
import com.facebook.react.bridge.NativeModule;
import com.facebook.react.bridge.ReactApplicationContext;
import com.facebook.react.module.model.ReactModuleInfo;
import com.facebook.react.module.model.ReactModuleInfoProvider;

import java.util.HashMap;
import java.util.Map;

/**
 * Makes the package an Android library for autolinking, so the app packs
 * libbiolang.so (build.gradle) and builds the C++ module (CMakeLists.txt,
 * named in react-native.config.js). The module itself is C++, registered by
 * the app's generated autolinking code: there is no Java module.
 */
public class BioLangPackage extends BaseReactPackage {
  @Nullable
  @Override
  public NativeModule getModule(@NonNull String name, @NonNull ReactApplicationContext context) {
    return null;
  }

  @NonNull
  @Override
  public ReactModuleInfoProvider getReactModuleInfoProvider() {
    return () -> {
      Map<String, ReactModuleInfo> none = new HashMap<>();
      return none;
    };
  }
}
