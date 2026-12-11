/**
 * Autolinking: on Android the module is C++, built by the app from
 * android/CMakeLists.txt and registered through BioLangModule.h; the Android
 * library around it (android/build.gradle, BioLangPackage) brings the
 * engine's libbiolang.so. (iOS registers the module in ios/BioLangOnLoad.mm.)
 *
 * @type {import('@react-native-community/cli-types').UserDependencyConfig}
 */
module.exports = {
  dependency: {
    platforms: {
      android: {
        cxxModuleCMakeListsModuleName: 'react-native-biolang',
        cxxModuleCMakeListsPath: 'CMakeLists.txt',
        cxxModuleHeaderName: 'BioLangModule',
      },
    },
  },
};
