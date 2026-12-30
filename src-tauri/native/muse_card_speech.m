// One user-initiated utterance. Only the audio tap runs outside the main queue.
#import <AVFoundation/AVFoundation.h>
#import <Foundation/Foundation.h>
#import <Speech/Speech.h>
#include <time.h>

typedef int (*MuseCancelled)(void *);
typedef void (*MuseDidStart)(void *);
typedef void (*MuseComplete)(void *, const char *error, const char *text);

static double nowSeconds(void) {
  return (double)clock_gettime_nsec_np(CLOCK_MONOTONIC) / NSEC_PER_SEC;
}

@interface MuseCardSpeech : NSObject {
  void *_context;
  MuseCancelled _cancelled;
  MuseComplete _complete;
  MuseDidStart _didStart;
  dispatch_source_t _timer;
  double _deadline, _started, _lastSpeech;
  SFSpeechRecognizer *_recognizer;
  SFSpeechAudioBufferRecognitionRequest *_request;
  SFSpeechRecognitionTask *_task;
  AVAudioEngine *_engine;
  BOOL _hasTap;
}
- (void)begin:(NSString *)locale context:(void *)context
    cancelled:(MuseCancelled)cancelled started:(MuseDidStart)didStart complete:(MuseComplete)complete;
@end

// Keep one session alive until completion. Delayed callbacks capture it weakly.
static MuseCardSpeech *active;

@implementation MuseCardSpeech

- (BOOL)stopAudio {
  BOOL ok = YES;
  @try {
    [_engine stop];
    if (_hasTap) [_engine.inputNode removeTapOnBus:0];
  } @catch (NSException *exception) {
    ok = NO;
  }
  _hasTap = NO;
  _engine = nil;
  // A tap can already be executing when it is removed. Close the input under
  // the same lock as append, without holding that lock while stopping the engine.
  @synchronized (self) {
    @try {
      [_request endAudio];
    } @catch (NSException *exception) {
      ok = NO;
    }
    _request = nil;
  }
  return ok;
}

- (void)finish:(const char *)error text:(NSString *)text {
  if (!_context) return;
  void *context = _context;
  _context = NULL;
  dispatch_source_cancel(_timer);
  if (![self stopAudio] && !error) error = "failed";
  if (error) [_task cancel];
  _task = nil;
  MuseComplete complete = _complete;
  active = nil;
  complete(context, error, error ? NULL : text.UTF8String);
}

- (BOOL)canProceed {
  if (!_context) return NO;
  if (_cancelled(_context)) [self finish:"cancelled" text:nil];
  else if (nowSeconds() >= _deadline) [self finish:"timeout" text:nil];
  else return YES;
  return NO;
}

- (void)tick {
  if (![self canProceed] || !_hasTap) return;
  double now = nowSeconds();
  if (!_lastSpeech && now - _started >= 8) {
    [self finish:"empty" text:nil];
  } else if (_lastSpeech && now - _lastSpeech >= 1.5) {
    // Stop capture on a pause. Give Speech time to deliver its final result.
    _deadline = MIN(_deadline, now + 5);
    if (![self stopAudio]) [self finish:"failed" text:nil];
  }
}

- (void)received:(SFSpeechRecognitionResult *)result error:(NSError *)error {
  if (![self canProceed]) return;
  if (error) {
    [self finish:"failed" text:nil];
  } else if (result.isFinal) {
    NSString *text = [result.bestTranscription.formattedString
        stringByTrimmingCharactersInSet:NSCharacterSet.whitespaceAndNewlineCharacterSet];
    [self finish:text.length ? NULL : "empty" text:text];
  } else if (result.bestTranscription.segments.count) {
    // Use only the activity signal. A partial transcript is never stored or sent.
    _lastSpeech = nowSeconds();
  }
}

- (void)append:(AVAudioPCMBuffer *)buffer {
  @synchronized (self) {
    @try {
      [_request appendAudioPCMBuffer:buffer];
    } @catch (NSException *exception) {
      dispatch_async(dispatch_get_main_queue(), ^{ [self finish:"failed" text:nil]; });
    }
  }
}

- (void)listen {
  if (![self canProceed]) return;
  if (!_recognizer.available || !_recognizer.supportsOnDeviceRecognition) {
    [self finish:"unavailable" text:nil];
    return;
  }
  @try {
    _engine = [AVAudioEngine new];
    AVAudioInputNode *input = _engine.inputNode;
    AVAudioFormat *format = [input outputFormatForBus:0];
    if (!format.channelCount || !(format.sampleRate > 0)) {
      [self finish:"unavailable" text:nil];
      return;
    }
    _request = [SFSpeechAudioBufferRecognitionRequest new];
    _request.requiresOnDeviceRecognition = YES;
    _request.shouldReportPartialResults = YES;
    __weak MuseCardSpeech *session = self;
    _task = [_recognizer recognitionTaskWithRequest:_request
        resultHandler:^(SFSpeechRecognitionResult *result, NSError *error) {
      dispatch_async(dispatch_get_main_queue(), ^{ [session received:result error:error]; });
    }];
    if (!_task) {
      [self finish:"unavailable" text:nil];
      return;
    }
    [input installTapOnBus:0 bufferSize:4096 format:format
        block:^(AVAudioPCMBuffer *buffer, __unused AVAudioTime *time) {
      [session append:buffer];
    }];
    _hasTap = YES;
    [_engine prepare];
    if (![self canProceed]) return;
    if (![_engine startAndReturnError:nil]) {
      [self finish:"unavailable" text:nil];
      return;
    }
    _started = nowSeconds();
    _deadline = _started + 30;
    _didStart(_context);
  } @catch (NSException *exception) {
    // Device removal or a format change can raise during engine setup.
    [self finish:"unavailable" text:nil];
  }
}

- (void)authorizeMicrophone {
  if (![self canProceed]) return;
  if (!_recognizer.available || !_recognizer.supportsOnDeviceRecognition) {
    [self finish:"unavailable" text:nil];
    return;
  }
  AVAuthorizationStatus status = [AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio];
  if (status == AVAuthorizationStatusAuthorized) {
    [self listen];
  } else if (status == AVAuthorizationStatusNotDetermined) {
    __weak MuseCardSpeech *session = self;
    [AVCaptureDevice requestAccessForMediaType:AVMediaTypeAudio completionHandler:^(BOOL granted) {
      dispatch_async(dispatch_get_main_queue(), ^{
        if (granted) [session listen];
        else [session finish:"denied" text:nil];
      });
    }];
  } else {
    [self finish:"denied" text:nil];
  }
}

- (void)begin:(NSString *)locale context:(void *)context
    cancelled:(MuseCancelled)cancelled started:(MuseDidStart)didStart complete:(MuseComplete)complete {
  _context = context;
  _cancelled = cancelled;
  _didStart = didStart;
  _complete = complete;
  _deadline = nowSeconds() + 60;
  __weak MuseCardSpeech *session = self;
  _timer = dispatch_source_create(DISPATCH_SOURCE_TYPE_TIMER, 0, 0, dispatch_get_main_queue());
  dispatch_source_set_timer(_timer, DISPATCH_TIME_NOW, 100 * NSEC_PER_MSEC, 10 * NSEC_PER_MSEC);
  dispatch_source_set_event_handler(_timer, ^{ [session tick]; });
  dispatch_resume(_timer);
  if (![self canProceed]) return;

  // TCC terminates binaries without privacy descriptions. Fail closed for
  // unpackaged development binaries rather than requesting a permission.
  NSBundle *bundle = NSBundle.mainBundle;
  if (![bundle objectForInfoDictionaryKey:@"NSSpeechRecognitionUsageDescription"] ||
      ![bundle objectForInfoDictionaryKey:@"NSMicrophoneUsageDescription"]) {
    [self finish:"unavailable" text:nil];
    return;
  }
  _recognizer = [[SFSpeechRecognizer alloc] initWithLocale:[NSLocale localeWithLocaleIdentifier:locale]];
  if (!_recognizer) {
    [self finish:"unavailable" text:nil];
    return;
  }
  SFSpeechRecognizerAuthorizationStatus status = SFSpeechRecognizer.authorizationStatus;
  if (status == SFSpeechRecognizerAuthorizationStatusAuthorized) {
    [self authorizeMicrophone];
  } else if (status == SFSpeechRecognizerAuthorizationStatusNotDetermined) {
    [SFSpeechRecognizer requestAuthorization:^(SFSpeechRecognizerAuthorizationStatus access) {
      dispatch_async(dispatch_get_main_queue(), ^{
        if (access == SFSpeechRecognizerAuthorizationStatusAuthorized) [session authorizeMicrophone];
        else [session finish:"denied" text:nil];
      });
    }];
  } else {
    [self finish:"denied" text:nil];
  }
}

@end

void muse_card_speech_recognize(int english, void *context, MuseCancelled cancelled, MuseDidStart didStart, MuseComplete complete) {
  dispatch_async(dispatch_get_main_queue(), ^{
    if ([active canProceed]) {
      complete(context, "failed", NULL);
      return;
    }
    active = [MuseCardSpeech new];
    [active begin:english ? @"en-US" : @"zh-CN" context:context cancelled:cancelled started:didStart complete:complete];
  });
}
