# @biolang/react-native on iOS: the C++ TurboModule (cpp/, registered by
# ios/BioLangOnLoad.mm) and the engine as a static library,
# ios/Frameworks/BioLang.xcframework. The XCFramework comes from, in order:
#
#   1. BIOLANG_IOS_XCFRAMEWORK, the path of a BioLang.xcframework (as the
#      release's biolang-c-ios archive has), set when running `pod install`;
#   2. the GitHub release of this package's version, listed with its SHA-256
#      in native.json: downloaded once into ~/Library/Caches/BioLang and
#      checked every time, so a damaged or swapped file is refused. (A
#      file: base_url in native.json reads a copy on disk instead.)

require "json"
require "digest"
require "fileutils"
require "net/http"
require "uri"

package = JSON.parse(File.read(File.join(__dir__, "package.json")))

# CocoaPods evaluates a podspec inside its own module, where a plain top-level
# `def` is not callable afterwards; a module of helpers is.
module BioLangPodHelpers
  module_function

  def biolang_fetch(url, to, redirects = 5)
    raise "BioLang: too many redirects fetching #{url}" if redirects.zero?
    uri = URI(url)
    Net::HTTP.start(uri.host, uri.port, use_ssl: uri.scheme == "https") do |http|
      http.request(Net::HTTP::Get.new(uri)) do |response|
        case response
        when Net::HTTPRedirection
          return biolang_fetch(URI.join(url, response["location"]).to_s, to, redirects - 1)
        when Net::HTTPSuccess
          File.open(to, "wb") { |file| response.read_body { |chunk| file.write(chunk) } }
        else
          raise "BioLang: downloading #{url} failed: HTTP #{response.code}"
        end
      end
    end
  end

  def biolang_xcframework(root)
    frameworks = File.join(root, "ios", "Frameworks")
    target = File.join(frameworks, "BioLang.xcframework")
    stamp = File.join(frameworks, ".source")

    local = ENV["BIOLANG_IOS_XCFRAMEWORK"]
    if local && !local.empty?
      source = File.expand_path(local)
      raise "BioLang: BIOLANG_IOS_XCFRAMEWORK is not a folder: #{source}" unless File.directory?(source)
      FileUtils.rm_rf(target)
      FileUtils.mkdir_p(frameworks)
      FileUtils.cp_r(source, target)
      File.write(stamp, "local #{source}\n")
      return
    end

    native = JSON.parse(File.read(File.join(root, "native.json")))
    entry = native["ios"]
    if entry.nil?
      return if File.directory?(target) # put there earlier, from a local build
      raise "BioLang: native.json lists no iOS library. In a checkout of the BioLang repository, " \
            "set BIOLANG_IOS_XCFRAMEWORK to a BioLang.xcframework when running pod install."
    end
    sha256 = entry["sha256"].downcase
    return if File.directory?(target) && File.exist?(stamp) && File.read(stamp).strip == sha256

    cache = File.join(Dir.home, "Library", "Caches", "BioLang")
    FileUtils.mkdir_p(cache)
    zip = File.join(cache, "#{sha256}-#{entry['name']}")
    unless File.exist?(zip) && Digest::SHA256.file(zip).hexdigest == sha256
      url = URI.join(native["base_url"], entry["name"]).to_s
      Pod::UI.puts "BioLang: downloading #{url}" if defined?(Pod::UI)
      partial = "#{zip}.part"
      if url.start_with?("file:")
        FileUtils.cp(URI(url).path, partial) # a mirror on disk
      else
        biolang_fetch(url, partial)
      end
      got = Digest::SHA256.file(partial).hexdigest
      if got != sha256
        File.delete(partial)
        raise "BioLang: #{url} is not the library this package was released with " \
              "(SHA-256 #{got}, expected #{sha256}); it was not used"
      end
      File.rename(partial, zip)
    end
    FileUtils.rm_rf(target)
    FileUtils.mkdir_p(frameworks)
    system("/usr/bin/unzip", "-q", "-o", zip, "-d", frameworks) or raise "BioLang: could not unzip #{zip}"
    raise "BioLang: #{zip} holds no BioLang.xcframework" unless File.directory?(target)
    File.write(stamp, "#{sha256}\n")
  end
end

BioLangPodHelpers.biolang_xcframework(__dir__)

Pod::Spec.new do |s|
  s.name         = "BioLangReactNative"
  s.version      = package["version"]
  s.summary      = package["description"]
  s.homepage     = package["homepage"]
  s.license      = package["license"]
  s.authors      = package["author"]

  s.platforms    = { :ios => min_ios_version_supported }
  s.source       = { :git => "https://github.com/oriclabs/biolang.git", :tag => "v#{s.version}" }

  s.source_files = "ios/*.{h,m,mm}", "cpp/**/*.{hpp,cpp,c,h}"
  # C++ headers: kept out of the pod's umbrella header, which Swift and
  # Objective-C modules read.
  s.private_header_files = "cpp/**/*.h"
  s.vendored_frameworks = "ios/Frameworks/BioLang.xcframework"
  # What the engine's static library needs besides: the C++ runtime (it has
  # some C++) and CoreFoundation (time zones).
  s.libraries = "c++"
  s.frameworks = "CoreFoundation"

  install_modules_dependencies(s)
end
